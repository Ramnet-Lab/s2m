# Demonstration Client User Guide

>  A guide to building, configuring, and using the Medusa 3 Demo Client to exercise the REST and WebSocket capabilities of the Medusa SDK.

---

## Table of Contents
- [Demonstration Client User Guide](#demonstration-client-user-guide)
  - [Table of Contents](#table-of-contents)
  - [Overview](#overview)
  - [Prerequisites](#prerequisites)
  - [Running and REPL Usage](#running-and-repl-usage)
  - [Commands](#commands)
    - [help](#help)
    - [health](#health)
    - [tracks \[amount\]](#tracks-amount)
    - [devices \[amount\]](#devices-amount)
    - [stream \[topic\]](#stream-topic)
    - [showcase](#showcase)
  - [Threading Model](#threading-model)
  - [Error Handling](#error-handling)
  - [Security](#security)
  - [Troubleshooting](#troubleshooting)
    - [Connection issues](#connection-issues)
    - [NATS Down](#nats-down)
    - [Consumer Queries](#consumer-queries)
    - [WebSocket](#websocket)
---

## Overview
The Medusa 3 Demo Client is a small REPL (read–eval–print loop) executable built to demonstrate the MedusaClientLibrary. It contains examples of how to:
 - Invoke REST endpoints for health, tracks, and devices.
 - Create and query durable and ephemeral [NATS consumers](https://docs.nats.io/nats-concepts/jetstream/consumers).
 - Connect to WebSocket services, register callbacks, subscribe/unsubscribe, and send sample frames.
 - Orchestrate an end-to-end demo through a single command.
  
This demo keeps all REPL handling on the main thread while registering lightweight callbacks for WebSocket traffic on the WebSocket I/O thread.

## Prerequisites
To run the demo client, it must first be configured and built following the instructions in [sdk/cpp/README.md](../cpp/README.md)

## Running and REPL Usage
Once built, the client can be run by navigating to **sdk/cpp/src/dist** and running **.\client_example_main.exe**
```powershell
# Run the demo from the directory that contains your .env
sdkclient\sdk\cpp\src\dist>.\client_example_main.exe

# You will see:
# -- MEDUSA 3 SAMPLE OEM CLIENT --
# -  Uses Medusa3 C++ Client SDK to Integrate with Client Manager -
#
# -  Starting REPL ... (Type 'help' for available commands) -
#
# ->>  # <- Prompt: enter commands like 'help', 'showcase', 'tracks 3', etc.
```
Type **help** for the list of commands.

Type **exit** or **quit** to terminate gracefully.

## Commands
### help
Prints the available REPL commands and brief descriptions.

Description: Show help from the REPL.

```powershell
# Displays usage details for all supported commands
->> help
```

### health
Retrieves and prints system health and consumer diagnostics via REST.

Description: Check health status and NATS connectivity.

Behavior:
 - Prints raw health payload from getHealth().
 - Parses health JSON into a typed struct via parseHealth().
 - Logs NATS connectivity and warnings if down.
 - Fetches and prints consumer health/metrics for a sample durable consumer.
  

```powershell
# Run health checks (synchronous REST calls)
->> health
```
Notes:
- getHealth() returns a string; if it begins with "Error:", do not parse as JSON.
- Consumer health/metrics use stream "medusa" and consumer "my-test-dur-consumer" in the demo.

### tracks [amount]
Posts sample tracks via REST and queries consumers.

Description: Post and query sample tracks (durable and ephemeral).

Behavior:
- **amount** is optional; default is 2.
- Posts **amount** sample track payloads (1-second spacing).
- Creates one durable and one ephemeral consumer for subject filter "medusa.omni.track.ui.one".
- Queries durable tracks and ephemeral tracks via REST.
  
```powershell
# Create 3 sample tracks, establish consumers, and query results
->> tracks 3
```
Notes:
- Invalid amount values default to 0; no posts occur in that case.
- Durable consumer: stream="medusa", name="my-test-dur-consumer"
- Ephemeral query: subject filter "medusa.omni.track.ui.one"

### devices [amount]
Posts sample devices via REST (no consumer queries in this command).

Description: Post sample devices.

Behavior:
- **amount** is optional; default is 2.
- Posts **amount** sample device payloads (1-second spacing).

```powershell
# Create 4 sample devices
->> devices 4
```
Notes:
- This command focuses on POST; consumer creation/query is demonstrated in tracks and showcase.

### stream [topic]
Placeholder for future configurable streaming demo.

Behavior:
- Intended to subscribe against a single topic and stream for a specified duration.
- Will use WebSocket (connect, subscribe, receive for N seconds, then cleanly unsubscribe/close).
  
Description: Placeholder (not yet implemented).
```powershell
# Will become a configurable streaming demo with topic + duration
->> stream medusa.omni.track.ui.one
```

### showcase
End-to-end demo combining REST and WebSocket functionality.
Flow:
1. REST: health, tracks (post + query), devices (post).
2. WebSocket: register callbacks, connect, subscribe to tracks/devices filters.
3. WebSocket: send sample tracks/devices for 10 seconds each.
4. WebSocket: listen for 15 seconds to receive frames via callbacks.
5. WebSocket: unsubscribe and close gracefully.
   
Description: Run the full demo scenario.
```powershell
# Launch the automated showcase of REST + WS operations
->> showcase
```

Notes:
- Uses clientId "test-client"
- Subscribes tracksFilter "medusa.omni.track.>"
- Subscribes devicesFilter "medusa.management.heartbeat.ui.*"
- Sends samples and logs all incoming frames via callbacks

End-to-End Showcase Flow

Description: Sequence overview of showcase command.
```mermaid
sequenceDiagram
  autonumber
  participant User
  participant DemoClient
  participant Medusa Client Manager REST_API
  participant Medusa Client Manager WebSocket

  User->>DemoClient: showcase
  DemoClient->>Medusa Client Manager REST_API: getHealth()
  Medusa Client Manager REST_API-->>DemoClient: Health JSON / Error string
  DemoClient->>Medusa Client Manager REST_API: postSampleTrack() x N
  Medusa Client Manager REST_API-->>DemoClient: Track POST responses
  DemoClient->>Medusa Client Manager REST_API: createConsumer(durable + ephemeral)
  Medusa Client Manager REST_API-->>DemoClient: OK
  DemoClient->>Medusa Client Manager REST_API: getDurableTracks / getEphemeralTracks
  Medusa Client Manager REST_API-->>DemoClient: Track results

  DemoClient->>Medusa Client Manager WebSocket: connectWebSocket(clientId)
  Medusa Client Manager WebSocket-->>DemoClient: Connected / Error via onWsError
  DemoClient->>Medusa Client Manager WebSocket: subscribeTracks(filter)
  DemoClient->>Medusa Client Manager WebSocket: subscribeDevices(filter)

  loop Send samples for 10s (each)
    DemoClient->>Medusa Client Manager WebSocket: sendSampleTrack()
    DemoClient->>Medusa Client Manager WebSocket: sendSampleDevice()
    Medusa Client Manager WebSocket-->>DemoClient: Callbacks onTrackData/onDeviceData
  end

  DemoClient-->>DemoClient: Sleep 15s (listen)
  DemoClient->>Medusa Client Manager WebSocket: unsubscribeTracks, unsubscribeDevices
  DemoClient->>Medusa Client Manager WebSocket: closeWebSocket()
```

## Threading Model
- The REPL loop and command handlers run on the main thread.
- WebSocket callbacks registered via MedusaServices (onTrackData, onDeviceData, onWsError, onGeneric) are invoked on the WS I/O thread.

## Error Handling
- REST calls return strings. If you see a prefix "Error:", treat it as an error condition and do not attempt JSON parsing.
- WebSocket transport or parse errors are delivered via onWsError; the demo logs them to stderr.
- The demo’s health command explicitly warns when NATS is down.
- All command handler exceptions are caught and logged; the REPL remains active.
  
## Security
- JWT_TOKEN must be provided via .env to authorize REST and WS operations.
- Treat JWTs as secrets. Do not commit tokens to version control or share them in logs.

## Troubleshooting
### Connection issues
- Verify that the server (Medusa Client Manager) designated by API_HOST and PORT in .env is reachable (firewall, DNS, VPN).
- Confirm that the JWT_TOKEN is valid and not expired.

### NATS Down
- health will log "NATS is down! Take action...." Investigate NATS brokers and connectivity.
  
### Consumer Queries
- Ensure the durable/ephemeral filters match your backend configuration and sample subjects.
- If getDurableTracks/getEphemeralTracks return empty results, confirm posts succeeded and subjects are correct.

###  WebSocket
- If connectWebSocket returns false, check network reachability and server certs (for WSS).
- onWsError messages can indicate protocol or subscription failures. 