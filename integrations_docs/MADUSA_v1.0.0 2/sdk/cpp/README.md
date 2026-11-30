# Medusa 3 Client SDK and Showcase Application - C++

This project contains both the Medusa 3 (M3) Client SDK and an example Showcase Application that gives context on how to use the SDK when implementing a client application.

The Software Development Kit provides a suite of well-defined functions, models, and interfaces for implenting C++ Client Applications of the Medusa 3 Web-based Client Manager.

The SDK itself is distributed as a Header-Only Library (.hpp) file along with its supporting third-party dependencies. It can be simply imported along with its third-party dependencies into a C++ project. A single reference ( `#include` ) statement of the MedusaClientLibrary.hpp gives access to the whole of the SDK's functionality. The intended way for SDK to be utilized is for a developer to declare an instance of the MedusaServices Class (ex. `MedusaServices service`) within their project - the sole service object handles both RESTful (HTTP) and WebSocket connections and gives access to all of the M3 Client Manager operations as well as handling underlying authorization.

Please Reference the Documents Folder (medusa-client-sdk_v1.0.0\v1.0.0\sdk\cpp). This is included with this product for the SDK's full specification as well as instructions on how to utilize the included Showcase Application (.exe).

We have included the source code for the Showcase Application (medusa-client-sdk_v1.0.0\v1.0.0\sdk\cpp\ShowcaseApplication\client_example_main.cpp).

The Setup Instructions below are for setting up a simple development environment for building and running the Showcase Application. For instructions on how to import and setup the SDK Library file in your own project, please see the included Client Library User Guide in the Documents Folder (medusa-client-sdk_v1.0.0\v1.0.0\sdk\cpp).

To be able to authorize with Medusa, you will need to be issues a token, see the authorization section of this document

---

---

## Simple C++ Developer Environment and Showcase Application Project Setup

- [Setup](#setup)
  - [Prerequisites](#prerequisites)
    - [On Windows](#on-windows)
    - [On Linux](#on-linux)
  - [General Configuration and Project Setup](#general-configuration-and-project-setup)
  - [On Windows with Visual Studio 2026](#on-windows-with-visual-studio-2026)
    - [Building and Running On Windows](#building-and-running-on-windows)
    - [Running Tests On Windows](#running-tests-on-windows)
  - [On Linux](#on-linux-1)
    - [Building and Running On Linux](#building-and-running-on-linux)
    - [Running Tests On Linux](#running-tests-on-linux)
- [Dependency Versions](#dependency-versions)

---

## Setup

This guide is for setting up a local developer environment for C++ in order to develop the M3 Client SDK and Showcase Application.

### Prerequisites

The MSVC tools are required. These can be obtained by installing Visual Studio 2026 Community Edition with the C++ Desktop Development Workflow installed.

### Configuration

In order to configure the SDK at runtime, you need a .env file next to your projects runnable or executable file.

The .env file needs to contain the following variables:

- API_HOST
- P0RT
- JWT_TOKEN
- SAMPLE_CATEGORY

API_HOST: Set this to localhost initially. This is the IP of the Medusa client manager, this value will be update on site to meet necessary Medusa IP and Port configurations

PORT: Set this to any port initially. This is the Port of the Medusa client manager, this value will be update on site to meet necessary Medusa IP and Port configurations

JWT_TOKEN: This token is Provided and needed to authenticate with Medusa 3

SAMPLE_CATEGORY: This is the type of device you are sending. Current available options are UI, RADAR, and EOIR.

```env
# Place this file at: sdk/cpp/src/dist/.env
# Required environment variables for demo client and SDK

API_HOST=localhost                                    # Hostname or IP of Medusa API
PORT=28456                                            # Port of Medusa API
JWT_TOKEN=eyJhbGciOi...                               # JWT obtained via a JWT token generator
SAMPLE_CATEGORY=EOIR                                  # Sample device type for sending tracks. Values include UI, RADAR, and EOIR

# Log Manager Configuration - optional environment variables
MEDUSA_LOG_LEVEL=info                                 # Logging levels include [debug,info,warning, error]
MEDUSA_LOG_OUTPUT=console                             # Logging output mode include [none,console,file,custom]
MEDUSA_LOG_FILE=/log/medusa.log                       # Logging output file name. Applies only to file mode. Has ability to create new file, but not directories
MEDUSA_LOG_BUFFER_SIZE=1000                           # Log buffer size in number of log lines, for file mode. can range between 1000 to 10000
MEDUSA_LOG_PERIDOC_FLUSH=true                         # Log buffer flush to file. Applies to file mode. Enabled by default for file output mode
MEDUSA_LOG_FLUSH_INTERVAL=5                           # Log buffer flush interval in seconds. Applies to file mode.
```

#### Running the Demo Client / Showcase Application

To run the showcase application, you will need run the executable (medusa-client-sdk_v1.0.0\v1.0.0\sdk\cpp\ShowcaseApplication)
