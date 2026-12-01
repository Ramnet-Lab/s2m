"""CoT outputs, configured on the dashboard's S2M tab (stored in outputs.json).

Each output sends one kind of traffic to one destination:

  content   "camera"      the triaged camera cue only (one b-m-p-s-p-i SPI,
                          or a delete when the target goes; see triage.py)
            "detections"  every s2m track, exactly as s2m writes it (s2m's
                          [cot] points at the local relay, RELAY below, and
                          the dashboard forwards each message)
            "lobs"        a line per sensor per s2m track, array to drone (TAK
                          u-d-f drawings; see lobs.py)
  transport "udp" or "tcp"
  mode      udp: "unicast", "multicast" (224.0.0.0-239.255.255.255, with ttl)
            or "broadcast"; tcp is always unicast (a client connection,
            reconnected on failure)
  host, port, ttl, enabled, name

Each output has its own sender thread and queue, so a slow or unreachable
TCP peer never holds up triage or the other outputs.
"""

import ipaddress
import json
import os
import queue
import re
import socket
import threading
import time
import uuid

CONTENTS = {"camera": "Camera cue (triaged target only)",
            "detections": "All detections (s2m tracks)",
            "lobs": "Lines of bearing (sensor to drone)"}
TRANSPORTS = ("udp", "tcp")
MODES = ("unicast", "multicast", "broadcast")
HOST_RE = re.compile(r"^[A-Za-z0-9.-]{1,253}$")


def validate(o):
    """Clean output dict, or raise ValueError with a message for the page."""
    name = str(o.get("name") or "").strip()[:60]
    if not name:
        raise ValueError("Name is required")
    content = o.get("content")
    if content not in CONTENTS:
        raise ValueError("Content must be one of: " + ", ".join(CONTENTS))
    transport = o.get("transport")
    if transport not in TRANSPORTS:
        raise ValueError("Transport must be udp or tcp")
    mode = o.get("mode") or "unicast"
    if mode not in MODES:
        raise ValueError("Mode must be unicast, multicast or broadcast")
    if transport == "tcp" and mode != "unicast":
        raise ValueError("TCP is unicast only")
    host = str(o.get("host") or "").strip()
    if not HOST_RE.match(host):
        raise ValueError("Not a valid IP address or hostname")
    try:
        ip = ipaddress.ip_address(host)
    except ValueError:
        ip = None
    if mode == "multicast" and not (ip and ip.version == 4 and ip.is_multicast):
        raise ValueError("Multicast needs an IPv4 group address, 224.0.0.0 to 239.255.255.255")
    if mode == "unicast" and ip and ip.is_multicast:
        raise ValueError(f"{host} is a multicast group: choose multicast")
    try:
        port = int(o.get("port"))
        ttl = int(o.get("ttl") or 1)
    except (TypeError, ValueError):
        raise ValueError("Port and TTL must be numbers")
    if not 1 <= port <= 65535:
        raise ValueError("Port must be 1 to 65535")
    if not 1 <= ttl <= 255:
        raise ValueError("TTL must be 1 to 255")
    oid = str(o.get("id") or "")
    if not re.fullmatch(r"out-[A-Za-z0-9]{1,32}", oid):
        oid = "out-" + uuid.uuid4().hex[:10]
    return {"id": oid, "name": name,
            "enabled": bool(o.get("enabled", True)), "content": content,
            "transport": transport, "mode": mode, "host": host, "port": port, "ttl": ttl}


def describe(o):
    if o["transport"] == "tcp":
        return f"tcp://{o['host']}:{o['port']}"
    extra = f", ttl {o['ttl']}" if o["mode"] == "multicast" else ""
    return f"udp {o['mode']} {o['host']}:{o['port']}{extra}"


class Sender:
    """One output: a queue and a thread that owns the socket."""

    def __init__(self, cfg):
        self.cfg = cfg
        self.q = queue.Queue(maxsize=200)
        self.sock = None
        self.alive = True
        self.sent = 0
        self.dropped = 0
        self.last_sent = None
        self.last_error = None
        self.last_error_t = None
        threading.Thread(target=self._run, daemon=True, name=f"out-{cfg['id']}").start()

    def put(self, data):
        try:
            self.q.put_nowait(data)
        except queue.Full:
            self.dropped += 1

    def stop(self):
        self.alive = False
        self.q.put(None)

    def _open(self):
        c = self.cfg
        if c["transport"] == "tcp":
            s = socket.create_connection((c["host"], c["port"]), timeout=3)
            s.settimeout(5)
            return s
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        if c["mode"] == "multicast":
            s.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_TTL, c["ttl"])
        elif c["mode"] == "broadcast":
            s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
        return s

    def _close(self):
        if self.sock:
            try:
                self.sock.close()
            except OSError:
                pass
        self.sock = None

    def _run(self):
        c = self.cfg
        retry_at = 0.0
        while self.alive:
            data = self.q.get()
            if data is None or not self.alive:
                break
            if self.sock is None and time.time() < retry_at:
                self.dropped += 1  # destination down: don't stall, drop until retry
                continue
            try:
                if self.sock is None:
                    self.sock = self._open()
                if c["transport"] == "tcp":
                    self.sock.sendall(data)
                else:
                    self.sock.sendto(data, (c["host"], c["port"]))
                self.sent += 1
                self.last_sent = time.time()
            except OSError as e:
                self.dropped += 1
                self.last_error, self.last_error_t = str(e), time.time()
                self._close()
                retry_at = time.time() + 5.0
        self._close()

    def status(self):
        return {"sent": self.sent, "dropped": self.dropped, "last_sent": self.last_sent,
                "last_error": self.last_error, "last_error_t": self.last_error_t,
                "connected": self.sock is not None}


class Outputs:
    def __init__(self, path):
        self.path = path
        self.lock = threading.Lock()
        self.cfgs = []
        self.senders = {}

    # ---- persistence ----
    def load(self, seed=None):
        """Read outputs.json; if missing, start from seed (a list of outputs)."""
        try:
            with open(self.path) as f:
                cfgs = [validate(o) for o in json.load(f)]
            seen = set()
            for c in cfgs:  # repair duplicate ids
                if c["id"] in seen:
                    c["id"] = "out-" + uuid.uuid4().hex[:10]
                seen.add(c["id"])
        except FileNotFoundError:
            cfgs = [validate(o) for o in (seed or [])]
            self._save(cfgs)
        except (OSError, ValueError, TypeError, AttributeError) as e:
            print(f"outputs: cannot read {self.path}: {e}; no outputs", flush=True)
            cfgs = []
        with self.lock:
            self._apply(cfgs)

    def _save(self, cfgs):
        tmp = self.path + ".tmp"
        with open(tmp, "w") as f:
            json.dump(cfgs, f, indent=1)
        os.replace(tmp, self.path)

    def _apply(self, cfgs):
        """Swap in a new list; restart only the senders whose settings changed."""
        old = self.senders
        self.senders = {}
        for c in cfgs:
            s = old.pop(c["id"], None)
            if s and s.cfg == c:
                self.senders[c["id"]] = s
            else:
                if s:
                    s.stop()
                if c["enabled"]:
                    self.senders[c["id"]] = Sender(c)
        for s in old.values():
            s.stop()
        self.cfgs = cfgs

    # ---- editing ----
    def upsert(self, o):
        c = validate(o)
        with self.lock:
            cfgs = [x for x in self.cfgs if x["id"] != c["id"]]
            idx = next((i for i, x in enumerate(self.cfgs) if x["id"] == c["id"]), len(cfgs))
            cfgs.insert(idx, c)
            self._save(cfgs)
            self._apply(cfgs)
        return c

    def remove(self, oid):
        with self.lock:
            cfgs = [x for x in self.cfgs if x["id"] != oid]
            self._save(cfgs)
            self._apply(cfgs)

    # ---- traffic ----
    def send(self, content, xml):
        data = xml.encode() if isinstance(xml, str) else xml
        with self.lock:
            targets = [self.senders[c["id"]] for c in self.cfgs
                       if c["content"] == content and c["id"] in self.senders]
        for s in targets:
            s.put(data)
        return len(targets)

    def has(self, content):
        with self.lock:
            return any(c["content"] == content and c["id"] in self.senders for c in self.cfgs)

    def snapshot(self):
        with self.lock:
            out = []
            for c in self.cfgs:
                s = self.senders.get(c["id"])
                out.append({**c, "dest": describe(c), "content_label": CONTENTS[c["content"]],
                            "status": s.status() if s else None})
        return {"outputs": out, "contents": CONTENTS}


def relay_loop(addr, outputs):
    """Receive s2m's track CoT on a local UDP port; forward to 'detections' outputs."""
    while True:
        try:
            s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
            s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            s.bind(addr)
            print(f"outputs: relaying s2m CoT from udp://{addr[0]}:{addr[1]}", flush=True)
            while True:
                data, _ = s.recvfrom(65535)
                outputs.send("detections", data)
        except OSError as e:
            print(f"outputs relay: {e}; retrying", flush=True)
            time.sleep(5)
