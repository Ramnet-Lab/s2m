// Test-capture kit shared by the 2D and 3D pages: the Take-off / Land / Event
// mark buttons, the notes shown when playback passes a mark, mark ticks on the
// playback sliders, delete for events and recordings, ARM / DISARM, GPS to
// all, and the GPS truth colours.
"use strict";
(function () {
  const ICON = { takeoff: "✈", land: "⛳", event: "✎" };
  const NAME = { takeoff: "Take-off", land: "Landed", event: "Event" };
  const esc = s => String(s).replace(/[&<>"']/g, c => ({ "&":"&amp;", "<":"&lt;", ">":"&gt;", '"':"&quot;", "'":"&#39;" }[c]));
  const hms = t => {
    const d = new Date(t * 1000), p = (n, w = 2) => String(n).padStart(w, "0");
    return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`;
  };

  const css = document.createElement("style");
  css.textContent = `
  #tkNotes { position:fixed; z-index:3000; right:14px; top:120px; display:flex; flex-direction:column; gap:8px;
    width:min(340px, calc(100vw - 28px)); pointer-events:none; }
  .tkNote { pointer-events:auto; background:rgba(15,20,25,.95); border:1px solid #f59e0b; border-left:5px solid #f59e0b;
    border-radius:8px; padding:8px 12px; color:#f8fafc; font:13px/1.35 -apple-system, system-ui, sans-serif;
    box-shadow:0 4px 16px rgba(0,0,0,.4); animation:tkIn .2s ease-out; }
  .tkNote.takeoff { border-color:#22c55e; } .tkNote.land { border-color:#3b82f6; }
  .tkNote b { font-size:14px; } .tkNote .tt { color:#94a3b8; font:12px ui-monospace, monospace; margin-left:6px; }
  .tkNote .nt { margin-top:3px; white-space:pre-wrap; word-break:break-word; }
  .tkNote .x { float:right; background:none; border:0; color:#94a3b8; cursor:pointer; font-size:14px; padding:0 0 0 8px; }
  @keyframes tkIn { from { transform:translateX(30px); opacity:0; } to { transform:none; opacity:1; } }
  .tkMark.takeoff { border-color:#22c55e !important; } .tkMark.land { border-color:#3b82f6 !important; } .tkMark.event { border-color:#f59e0b !important; }
  .tkTicks { position:absolute; left:0; top:0; width:0; height:0; }
  .tkTicks span { position:absolute; width:4px; height:16px; margin-left:-2px; border-radius:2px; background:#f59e0b; cursor:help; box-shadow:0 0 0 1px #0f172a; }
  .tkTicks span.takeoff { background:#22c55e; } .tkTicks span.land { background:#3b82f6; }
  .tkMarks { color:#cbd5e1; font-size:12px; margin-top:3px; }
  .tkMarks i { font-style:normal; margin-right:8px; }
  .acts button.del { color:#fca5a5; }
  .tkArm { font-weight:700 !important; letter-spacing:.05em; }
  .tkArm.arm { color:#fca5a5 !important; border-color:#b91c1c !important; }
  .tkArm.disarm { color:#fcd34d !important; border-color:#b45309 !important; }
  .tkArm.arm.lit { background:#dc2626 !important; color:#fff !important; border-color:#dc2626 !important; cursor:default;
    box-shadow:0 0 0 2px rgba(220,38,38,.35), 0 0 14px rgba(220,38,38,.65); }
  .tkArm.disarm.lit { background:#f59e0b !important; color:#111 !important; border-color:#f59e0b !important; cursor:default;
    box-shadow:0 0 0 2px rgba(245,158,11,.35), 0 0 14px rgba(245,158,11,.6); }
  body.tkDisarmed #map, body.tkDisarmed #cesium { outline:3px solid #f59e0b; outline-offset:-3px; }
  .evhead .tkGpsAll { margin-left:auto; margin-right:6px; color:#7dd3fc !important; border:1px solid #0369a1 !important;
    border-radius:5px; padding:2px 8px !important; font-size:12px; font-weight:600; cursor:pointer; background:transparent !important; }
  .evhead .tkGpsAll:disabled { opacity:.6; cursor:wait; }`;
  document.head.appendChild(css);
  const box = document.createElement("div");
  box.id = "tkNotes";
  document.body.appendChild(box);

  /** Show a mark as a note card for `secs` (0 = until closed). */
  function note(m, prefix, secs = 10) {
    const el = document.createElement("div");
    el.className = "tkNote " + (m.kind || "event");
    el.innerHTML = `<button class="x" title="Close">✕</button><b>${ICON[m.kind] || "✎"} ${esc(prefix || "")}${NAME[m.kind] || "Event"}</b>`
      + `<span class="tt">${m.t ? hms(m.t) : ""}</span>${m.note ? `<div class="nt">${esc(m.note)}</div>` : ""}`;
    el.querySelector(".x").onclick = () => el.remove();
    box.prepend(el);
    while (box.children.length > 5) box.lastChild.remove();
    if (secs) setTimeout(() => el.remove(), secs * 1000);
  }

  // Playback: show each mark once as the time passes it. A jump (back, or
  // more than 5 s on) resets without showing what was skipped.
  const last = {};
  function follow(key, marks, t, prefix) {
    const prev = last[key];
    last[key] = t;
    if (prev == null || t < prev || t - prev > 5) return;
    for (const m of marks || []) if (m.t > prev && m.t <= t) note(m, prefix);
  }
  function reset(key) { delete last[key]; }

  /** Tick marks under a playback slider: marks at m.t, slider from t0 over span s. */
  function ticks(slider, marks, t0, span) {
    let row = slider.parentElement.querySelector(".tkTicks");
    if (!row) { row = document.createElement("div"); row.className = "tkTicks"; slider.parentElement.appendChild(row); }
    // The bar is the slider's offsetParent (position:absolute), so offsets line up.
    const sig = JSON.stringify([marks, t0, span, slider.offsetLeft, slider.offsetTop, slider.offsetWidth]);
    if (row._sig === sig) return;
    row._sig = sig;
    row.innerHTML = "";
    if (!span) return;
    const left = slider.offsetLeft, w = slider.offsetWidth, top = slider.offsetTop + slider.offsetHeight / 2 - 8;
    for (const m of marks || []) {
      const f = (m.t - t0) / span;
      if (!(f >= 0 && f <= 1)) continue;
      const s = document.createElement("span");
      s.className = m.kind;
      s.style.left = (left + 8 + f * (w - 16)) + "px";
      s.style.top = top + "px";
      s.title = `${NAME[m.kind] || "Event"} ${hms(m.t)}${m.note ? ": " + m.note : ""}`;
      row.appendChild(s);
    }
  }

  /** A one-line list of marks for an event or recording row. */
  function summary(marks) {
    if (!marks || !marks.length) return "";
    return `<div class="tkMarks">` + marks.slice(0, 6).map(m =>
      `<i title="${esc(m.note || "")}">${ICON[m.kind] || "✎"} ${hms(m.t).slice(0, 8)}${m.note ? " " + esc(m.note.length > 24 ? m.note.slice(0, 24) + "…" : m.note) : ""}</i>`).join("")
      + (marks.length > 6 ? `<i>+${marks.length - 6} more</i>` : "") + `</div>`;
  }

  /** Confirm, then DELETE `url`. True if deleted. */
  async function del(url, what) {
    if (!confirm(`Delete ${what}?\n\nThis removes it from disk for good (and any GPS attached to it).`)) return false;
    try {
      const r = await fetch(url, { method: "DELETE" });
      if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error || "HTTP " + r.status);
      return true;
    } catch (e) { alert("Delete: " + e.message); return false; }
  }

  /** Delete all: every detection event (`n` of them), not flight recordings. True if done. */
  async function delAll(n) {
    if (!n) { alert("No detection events to delete."); return false; }
    if (!confirm(`Delete all ${n} detection event${n === 1 ? "" : "s"}?\n\nThis removes them from disk for good (and any GPS attached to them).`
      + " An event still recording is kept, and flight recordings (raw array data) are not touched.")) return false;
    try {
      const r = await fetch("/api/events", { method: "DELETE" });
      if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error || "HTTP " + r.status);
      return true;
    } catch (e) { alert("Delete all: " + e.message); return false; }
  }

  // ⇪ GPS to all: GPS that arrives after all the tests, one file per source
  // for the whole day (each tracker's CSV, the drone's flight logs). Each file
  // is cut onto every flight recording and detection event in its time span,
  // as if uploaded to each one. Several files can be picked at once.
  function gpsAll(btn, done) {
    const inp = document.createElement("input");
    inp.type = "file"; inp.multiple = true; inp.accept = ".csv,.json,text/csv,text/plain,application/json";
    inp.onchange = async () => {
      if (!inp.files.length) return;
      const lines = [], was = btn && btn.textContent;
      if (btn) { btn.disabled = true; btn.textContent = "⇪ Uploading…"; }
      for (const f of inp.files) {
        try {
          const r = await fetch("/api/truth?file=" + encodeURIComponent(f.name), { method: "POST", headers: { "Content-Type": "text/csv" }, body: await f.text() });
          const j = await r.json().catch(() => ({}));
          if (!r.ok) throw new Error(j.error || "HTTP " + r.status);
          const recs = j.recordings.map(x => `${x.label} (${x.points} pts)`);
          const named = j.events.filter(x => x.label).map(x => `${x.label} (${x.points} pts)`);
          const auto = j.events.length - named.length;
          lines.push(`✓ ${f.name} → ` + [...recs, ...named, auto ? `${auto} detection event${auto === 1 ? "" : "s"}` : ""].filter(Boolean).join(", "));
        } catch (e) { lines.push(`✗ ${f.name}: ${e.message}`); }
      }
      if (btn) { btn.disabled = false; btn.textContent = was; }
      alert("GPS to all\n\n" + lines.join("\n\n")
        + "\n\nRe-track a flight to see its GPS truth. A file uploaded again replaces its earlier upload; the other files stay.");
      if (done) done();
    };
    inp.click();
  }

  // GPS truth colours: one per source (file), from its name so it is mostly
  // the same each time, but never two sources in one colour while colours
  // are left.
  const GPS_COLORS = ["#22d3ee", "#a3e635", "#f472b6", "#facc15", "#c084fc", "#fb923c", "#f8fafc"];
  const gpsCol = new Map();
  function gpsColor(d) {
    if (!d.gps) return "#f8fafc";
    const src = String(d.uid).replace(/^GPS /, "").split(":")[0];
    if (!gpsCol.has(src)) {
      let h = 0;
      for (const c of src) h = (h * 31 + c.charCodeAt(0)) >>> 0;
      const used = new Set(gpsCol.values());
      let i = h % GPS_COLORS.length;
      for (let k = 1; k < GPS_COLORS.length && used.has(GPS_COLORS[i]); k++) i = (i + 1) % GPS_COLORS.length;
      gpsCol.set(src, GPS_COLORS[i]);
    }
    return gpsCol.get(src);
  }

  // ARM / DISARM: s2m's master switch. The lit button is the state (● ARMED
  // red, ■ DISARMED amber); the other one changes it, after a confirm.
  const armBtns = [];
  let armed = null;
  function armShow(st) {
    armed = !!st.armed;
    const since = st.since ? " since " + hms(st.since).slice(0, 8) : "";
    for (const b of armBtns) {
      const isArm = b.dataset.arm === "1", lit = isArm === armed;
      b.classList.toggle("lit", lit);
      b.textContent = isArm ? (armed ? "● ARMED" : "ARM") : (armed ? "DISARM" : "■ DISARMED");
      b.title = lit
        ? (armed ? `Armed${since}: arrays connected, detections logged and sent out (FAAD, TAK)`
                 : `Disarmed${since}: arrays disconnected, nothing detected, logged or sent out. CoT coming in (FAAD, TAK) still shows.`)
        : (isArm ? "ARM: connect the arrays, log detections and send them out (FAAD, TAK)"
                 : "DISARM: close the arrays' websockets and send nothing out (CoT coming in still shows)");
    }
    document.body.classList.toggle("tkDisarmed", !armed);
  }
  async function armSet(on) {
    const msg = on
      ? "ARM s2m?\n\nThe arrays connect, detections are logged as events, and they go out on the outputs (FAAD, TAK)."
      : "DISARM s2m?\n\nThe arrays' websockets close and nothing is sent out (FAAD, TAK, camera). Nothing is detected or logged until you ARM again."
        + " CoT coming in (FAAD's tracks, TAK) still shows on the map." + (window.recOn ? "\n\nThe running recording is stopped and saved." : "");
    if (!confirm(msg)) return;
    try {
      const r = await fetch("/api/arm", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ armed: on }) });
      const j = await r.json().catch(() => ({}));
      if (!r.ok) throw new Error(j.error || "HTTP " + r.status);
      armShow(j);
    } catch (e) { alert((on ? "Arm" : "Disarm") + ": " + e.message); }
  }
  function armButton(isArm, cls) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = (cls || "") + " tkArm " + (isArm ? "arm" : "disarm");
    b.dataset.arm = isArm ? "1" : "0";
    b.textContent = isArm ? "ARM" : "DISARM";
    b.addEventListener("click", () => { if (armed !== null && armed !== isArm) armSet(isArm); });
    armBtns.push(b);
    if (armed !== null) armShow({ armed });
    return b;
  }
  async function armPoll() {
    try { const r = await fetch("/api/arm"); if (r.ok) armShow(await r.json()); } catch (e) {}
  }
  armPoll();
  setInterval(armPoll, 2000);

  /** After `anchor` (the Record button), in the order of a test:
   *  Test SOP, ARM, Take-off, Land, DISARM, Event. */
  function buttons(anchor, cls) {
    // Test SOP sits just left of ARM.
    const sop = document.getElementById("sopBtn");
    if (sop) { anchor.after(sop); anchor = sop; }
    for (const kind of ["arm", "takeoff", "land", "disarm", "event"]) {
      if (kind === "arm" || kind === "disarm") {
        const a = armButton(kind === "arm", cls);
        anchor.after(a);
        anchor = a;
        continue;
      }
      const b = document.createElement("button");
      b.className = (cls || "") + " tkMark " + kind;
      b.type = "button";
      b.textContent = `${ICON[kind]} ${kind === "takeoff" ? "Take-off" : kind === "land" ? "Land" : "Event"}`;
      b.title = `Mark ${NAME[kind].toLowerCase()} now, with a note. Saved in the recording and the event, and shown again when they are played back.`;
      b.addEventListener("click", async () => {
        const t = Date.now() / 1000;
        const txt = prompt(`${NAME[kind]} at ${hms(t)}. Note (optional):`, kind === "takeoff" ? "Take-off: " : kind === "land" ? "Landed: " : "");
        if (txt === null) return;
        try {
          const r = await fetch("/api/mark", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ kind, note: txt }) });
          const j = await r.json();
          if (!r.ok) throw new Error(j.error || "HTTP " + r.status);
          note(j, "", 8);
          if (!j.recording) note({ kind: "event", t: j.t, note: "Not recording: this mark is only in the marks log (marks.jsonl in the recordings folder)" + (j.event ? " and the current detection event" : "") + ". Press ● Record first to keep marks with the test." }, "⚠ ", 12);
        } catch (e) { alert("Mark: " + e.message); }
      });
      anchor.after(b);
      anchor = b;
    }
  }

  window.TK = { note, follow, reset, ticks, summary, del, delAll, gpsAll, gpsColor, buttons, hms };
})();
