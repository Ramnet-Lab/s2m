# Client SDK User Guide

> A concise guide to integrating, configuring, and using the Medusa 3 Client SDK.

---

## Table of Contents

- [Overview](#overview)
- [Setup](#setup)
- [Functions and Usage](#functions-and-usage)
  - [Health and Status Services](#health-and-status-services)
  - [Tracks Services](#tracks-services)
  - [Consumer Services](#consumer-services)
  - [Device Services](#device-services)
  - [Websocket Services](#websocket-services)
    - [Websocket Tracks](#websocket-tracks)
    - [Websocket Devices](#websocket-devices)
    - [Websocket Commands](#websocket-commands)
  - [Log Manager](#log-manager)
- [General Troubleshooting](#general-troubleshooting)
- [JWT Token Generator](#jwt-token-generator)

---

## Overview

This SDK provides our standard toolkit for client interfacing with our Medusa 3 Web API.
The intended use is to distribute for use in other projects.

### Requirements

- C++
- Visual Studio 2026
- Windows/Linux

### SDKClient Version

- 1.0.0

---
---

## Setup

This SDK is a Header-Only Library that uses dependencies of the same paradigm. You will not need to compile to utilize them.

- Have your desired C++ Development Environment Setup along with your initial main .cpp project file.
- Create an include folder / directory or utilize whatever you have specified as the location for keeping your project's dependencies.
- Move the medusa3sdk (uncompressed) folder into the directory from the prior step. This will bring our MedusaClientLibrary.hpp file and all the needed third-party dependency files into your project's referenced directory.
- In your source code where needed, import ( `#include `) our MedusaClientLibrary.hpp file
- Create a MedusaServices Object Instance - example: `MedusaServices service`
- That's it! Good luck developing your Application.

### Configure .env for SDK Client Application's Use

- Create a file ```.env```.
- It will need to live / sit next to the Client Application that uses this SDK to be referenced.
- Include in the ```.env``` the following

```env
# Place this file at: sdk/cpp/src/dist/.env
# Required environment variables for demo client and SDK

API_HOST=localhost                                    # Hostname or IP of Medusa API
PORT=28456                                            # Port of Medusa API
JWT_TOKEN=eyJhbGciOi...                               # JWT obtained via a JWT token generator
SAMPLE_CATEGORY=EOIR                                  # Sample device type for sending tracks. Values include UI, RADAR, and EOIR

# Log Manager Confirguration - optional environment variables
MEDUSA_LOG_LEVEL=info                                 # Logging levels include [debug,info,warning, error]
MEDUSA_LOG_OUTPUT=console                             # Logging output mode include [none,console,file,custom]
MEDUSA_LOG_FILE=/log/medusa.log                       # Logging output file name. Applies only to file mode. Has ability to create new file, but not directories
MEDUSA_LOG_BUFFER_SIZE=1000                           # Log buffer size in number of log lines, for file mode. can range between 1000 to 10000
MEDUSA_LOG_PERIDOC_FLUSH=true                         # Log buffer flush to file. Applies to file mode. Enabled by default for file output mode
MEDUSA_LOG_FLUSH_INTERVAL=5                           # Log buffer flush interval in seconds. Applies to file mode.
```

See the ```README.md```, located at ```sdk/cpp/```, for our recommended instructions on compiling and running a C++ application that uses this SDK.

---
---

## Functions and Usage

Function Documentation

---

### Health and Status Services

#### `parseHealth(healthJson)`

**Description:**
Parse the json called healthJson.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `healthJson` | `string` | Yes | Json string |

**Returns:**

- `HealthStatus` - hs

**Example:**

```cpp
HealthStatus parseHealth(const std::string& healthJson)
```

---

#### `getHealth()`

**Description:**
Get the Heath status.

**Returns:**

- `auto` - makeGetRequest()

**Example:**

```cpp
auto getHealth()
```

---

#### `isNATSUp()`

**Description:**
Get the NATS status.

**Returns:**

- `bool` - HealthStatus.nats_connected

**Example:**

```cpp
bool isNATSUp()
```

---

#### `isJetStreamAvailable()`

**Description:**
Get the Jetstream status.

**Returns:**

- `bool` - HealthStatus.jetstream_available

**Example:**

```cpp
bool isJetStreamAvailable()
```

---

### Tracks Services

#### `getEphemeralTracks(&subjectFilter, lookback, limit, timeout)`

**Description:**
Get ephemeral tracks.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&subjectFilter` | `string` | Yes | subjectFilter string |
| `lookback` | `int` | Yes | lookback int |
| `limit` | `int` | Yes | limit int |
| `timeout` | `int` | Yes | timeout int |

**Returns:**

- `auto` - makeGetRequest()

**Example:**

```cpp
auto getEphemeralTracks(const std::string &subjectFilter, int lookback = 5, int limit = 1, int timeout = 5)
```

---

#### `getDurableTracks(&stream, &consumerName, limit, timeout)`

**Description:**
Get durable tracks.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&stream` | `string` | Yes | stream string |
| `&consumerName` | `string` | Yes | consumerName string |
| `limit` | `int` | Yes | limit int |
| `timeout` | `int` | Yes | timeout int |

**Returns:**

- `auto` - makeGetRequest()

**Example:**

```cpp
auto getDurableTracks(const std::string &stream, const std::string &consumerName, int limit = 1, int timeout = 5)
```

---

#### `postTrack(&instance_id, category, &body, &content_type)`

**Description:**
Post a track.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&instance_id` | `string` | Yes | subject_id string |
| `category` | `string` | Yes | category string |
| `&body` | `string` | Yes | body string |
| `&content_type` | `string` | Yes | content_type string |

**Returns:**

- `auto` - makePostRequest()

**Example:**

```cpp
auto postTrack(const std::string &instance_id, const std::string category, const std::string &body, const std::string &content_type)
```

---

#### `postSampleTrack(key)`

**Description:**
Post a sample track.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `key` | `int` | Yes | key int |

**Returns:**

- `auto` - postTrack()

**Example:**

```cpp
auto postSampleTrack(int key = 1)
```

---

### Consumer Services

#### `getConsumer(&stream, &consumer)`

**Description:**
Get a consumer.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&stream` | `string` | Yes | stream string |
| `&consumer` | `string` | Yes | consumer string |

**Returns:**

- `auto` - makeGetRequest()

**Example:**

```cpp
auto getConsumer(const std::string &stream, const std::string &consumer)
```

---

#### `getConsumerHealth(&stream, &consumer)`

**Description:**
Get consumer health.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&stream` | `string` | Yes | stream string |
| `&consumer` | `string` | Yes | consumer string |

**Returns:**

- `auto` - makeGetRequest()

**Example:**

```cpp
auto getConsumerHealth(const std::string &stream, const std::string &consumer)
```

---

#### `getConsumerMetrics(&stream, &consumer, samples)`

**Description:**
Get consumer metrics.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&stream` | `string` | Yes | stream string |
| `&consumer` | `string` | Yes | consumer string |
| `samples` | `int` | Yes | samples int |

**Returns:**

- `auto` - makeGetRequest()

**Example:**

```cpp
auto getConsumerMetrics(const std::string& stream, const std::string& consumer, int samples = 10)
```

---

#### `getConsumerList(&stream)`

**Description:**
Get consumer list.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&stream` | `string` | Yes | stream string |

**Returns:**

- `auto` - makeGetRequest()

**Example:**

```cpp
auto getConsumerList(const std::string &stream)
```

---

#### `createConsumer(&stream, &consumerName, &subjectFilter, durable, &policy)`

**Description:**
Create a consumer.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&stream` | `string` | Yes | stream string |
| `&consumerName` | `string` | Yes | consumerName string |
| `&subjectFilter` | `string` | Yes | subjectFilter string |
| `durable` | `bool` | Yes | durable bool |
| `&policy` | `string` | Yes | policy string |

**Returns:**

- `auto` - makePostRequest()

**Example:**

```cpp
auto createConsumer(const std::string &stream, const std::string &consumerName, const std::string &subjectFilter, bool durable, const std::string &policy = "all")
```

---

### Device Services

#### `getDevices()`

**Description:**
Get devices.

**Returns:**

- `auto` - makeGetRequest()

**Example:**

```cpp
auto getDevices()
```

---

#### `getDevice(device_id)`

**Description:**
Get a device.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `device_id` | `string` | Yes | device_id string |

**Returns:**

- `auto` - makeGetRequest()

**Example:**

```cpp
auto getDevice(const std::string device_id)
```

---

#### `getEphemeralDevices(&subjectFilter, lookback, limit, timeout)`

**Description:**
Get ephemeral device.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&subjectFilter` | `string` | Yes | subjectFilter string |
| `lookback` | `int` | Yes | lookback int |
| `limit` | `int` | Yes | limit int |
| `timeout` | `int` | Yes | timeout int |

**Returns:**

- `auto` - makeGetRequest()

**Example:**

```cpp
auto getEphemeralDevices(const std::string &subjectFilter, int lookback = 5, int limit = 1, int timeout = 5)
```

---

#### `getDurableDevices(&stream, &consumerName, limit, timeout)`

**Description:**
Get durable devices.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&stream` | `string` | Yes | stream string |
| `&consumerName` | `string` | Yes | consumerName string |
| `limit` | `int` | Yes | limit int |
| `timeout` | `int` | Yes | timeout int |

**Returns:**

- `auto` - makeGetRequest()

**Example:**

```cpp
auto getDurableDevices(const std::string &stream, const std::string &consumerName, int limit = 1, int timeout = 5)
```

---

#### `postDevice(&instance_id, &body, &content_type)`

**Description:**
Post a device.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&instance_id` | `string` | Yes | subject_id string |
| `&body` | `string` | Yes | body string |
| `&content_type` | `string` | Yes | content_type string |

**Returns:**

- `auto` - makePostRequest()

**Example:**

```cpp
auto postDevice(const std::string &instance_id, const std::string &body, const std::string &content_type)
```

---

#### `postSampleDevice(key)`

**Description:**
Post a sample device.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `key` | `int` | Yes | key int |

**Returns:**

- `auto` - postDevice()

**Example:**

```cpp
auto postSampleDevice(int key = 1)
```

---

### Websocket Services

#### `connectWebSocket(client_id)`

**Description:**
Create a websocket connection.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `client_id` | `string` | Yes | ID of client |

**Returns:**

- `bool` - connection_status()

**Example:**

```cpp
bool connectWebSocket(std::string client_id = "test-client")
```

---

#### `sendMessage(&text)`

**Description:**
Send a message via Websocket.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&text` | `string` | Yes | message string |

**Returns:**

- `bool` - sendTextMessage()

**Example:**

```cpp
bool sendMessage(const std::string &text)
```

---

#### `subscribeToTopic(&topic, &client_id)`

**Description:**
Subscribe to a Topic

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&topic` | `string` | Yes | topic string |
| `&client_id` | `string` | Yes | client_id string |

**Returns:**

- `void`

**Example:**

```cpp
void subscribeToTopic(const std::string &topic, const std::string &client_id)
```

---

#### `unsubscribeFromTopic(&topic, &instanceId)`

**Description:**
Unscubscribe from a topic.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&topic` | `string` | Yes | topic string |
| `&instanceId` | `string` | Yes | instanceId string |

**Returns:**

- `void`

**Example:**

```cpp
void unsubscribeFromTopic(const std::string &topic, const std::string &instanceId)
```

---

#### `closeWebSocket()`

**Description:**
Close Websocket connection.

**Returns:**

- `void`

**Example:**

```cpp
void closeWebSocket()
```

---

### Websocket Tracks

#### `subscribeTracks()`

**Description:**
Subscribe to tracks.

**Returns:**

- `void`

**Example:**

```cpp
void subscribeTracks()
```

---

#### `unsubscribeTracks(&instanceId)`

**Description:**
Unsubscribe from tracks.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&instanceId` | `string` | Yes | consumer string |

**Returns:**

- `void`

**Example:**

```cpp
void unsubscribeTracks(const std::string &instanceId)
```

---

#### `sendTrack(&trackAsStr, &instanceId, &category)`

**Description:**
Send a track.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&trackAsStr` | `string` | Yes | track string |
| `&instanceId` | `string` | Yes | instanceId string |
| `&category` | `string` | Yes | category string |

**Returns:**

- `void`

**Example:**

```cpp
void sendTrack(const std::string &trackAsStr, const std::string &instanceId, const std::string &category)
```

---

#### `sendSampleTracks()`

**Description:**
Send a sample Track.

**Returns:**

- `void`

**Example:**

```cpp
void sendSampleTracks()
```

---

#### `receiveTracksViaWebSocket(&client_id, &tracksSubjectFilter, onTracks, onError)`

**Description:**
Recieve tracks via websocket.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&client_id` | `string` | Yes | client_id string |
| `&tracksSubjectFilter` | `string` | Yes | tracksSubjectFilter string |
| `onTracks` | `function<void>` | Yes | onTracks function |
| `onError` | `function<void>` | Yes | onError function |

**Returns:**

- `bool`

**Example:**

```cpp
bool receiveTracksViaWebSocket(const std::string &client_id,
                                const std::string &tracksSubjectFilter,
                                std::function<void(const nlohmann::json &)> onTracks,
                                std::function<void(const std::string &)> onError)
```

---

### Websocket Devices

#### `subscribeDevices()`

**Description:**
Subscribe to devices.

**Returns:**

- `void`

**Example:**

```cpp
void subscribeDevices()
```

---

#### `unsubscribeDevices(&instanceId)`

**Description:**
Unsubscribe from devices.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&instanceId` | `string` | Yes | instanceId string |

**Returns:**

- `void`

**Example:**

```cpp
void unsubscribeDevices(const std::string &instanceId)
```

---

#### `sendDevice(&deviceAsStr, &instanceId)`

**Description:**
Send a device.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&deviceAsStr` | `string` | Yes | device string |
| `&instanceId` | `string` | Yes | instanceId string |

**Returns:**

- `void`

**Example:**

```cpp
void sendDevice(const std::string &deviceAsStr, const std::string &instanceId)
```

---

#### `sendSampleDevice()`

**Description:**
Send a sample device.

**Returns:**

- `void`

**Example:**

```cpp
void sendSampleDevice()
```

---

#### `receiveDevicesViaWebSocket(&client_id, &deviceSubjectFilter, onDevice, onError)`

**Description:**
Recieve devices via websocket.

**Parameters:**

| Name | Type | Required | Description |
|------|------|----------|-------------|
| `&client_id` | `string` | Yes | client_id string |
| `&tracksSubjectFilter` | `string` | Yes | deviceSubjectFilter string |
| `onTracks` | `function<void>` | Yes | onDevice function |
| `onError` | `function<void>` | Yes | onError function |

**Returns:**

- `bool`

**Example:**

```cpp
bool receiveDevicesViaWebSocket(const std::string &client_id,
                                const std::string &deviceSubjectFilter,
                                std::function<void(const nlohmann::json &)> onDevice,
                                std::function<void(const std::string &)> onError)
```

---

### Websocket Commands

Coming in future updates

---
---

### Log Manager

Coming in future updates

---
---

## General Troubleshooting

Use this section to help diagnose common issues.

### Common Issues

#### Issue 1: Issue Name

**Possible Causes:**

- Cause of issue

**Resolution:**

- Solution to issue

---
---

## JWT Token Generator

See `JWT Token Generator.md` for further documentation. This is shipped with the Token Generator Application. If you are a Verified OEM user with access to this SDK and you do not have a valid JWT Verification Token, please contact the provider / issuer of this SDK to obtain a token for proper authorization.
