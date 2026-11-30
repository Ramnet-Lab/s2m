#!/usr/bin/env bash
# ============================================================
# build.sh - Build client_example_main into the dist folder
# Platform: Linux/macOS with g++
# Usage: Run from the project root: ./build.sh
# ============================================================

set -euo pipefail

# Verify that g++ is available
if ! command -v g++ >/dev/null 2>&1; then
  echo "Error: g++ not found. Please install g++ and ensure it is in your PATH."
  exit 1
fi

# Define source and output directories
SRC_DIR="sdk/cpp/src"
DIST_DIR="${SRC_DIR}/dist"

# Ensure the output directory exists
if [ ! -d "${DIST_DIR}" ]; then
  echo "Creating output directory: ${DIST_DIR}"
  mkdir -p "${DIST_DIR}"
fi

# Compile and link:
# - -std=gnu++17 : Use GNU C++17 standard
# - -O2          : Optimization level 2
# - -Wall        : Enable most compiler warnings
# - -Wextra      : Enable extra warnings
# - -pthread     : Enable POSIX threads support
# - -I           : Include directories for headers
# - -lssl        : Link against OpenSSL SSL library
# - -lcrypto     : Link against OpenSSL Crypto library
# - -ldl         : Link against dynamic loading library (dlopen)
# - -o           : Set output binary path
echo "Building client_example_main..."
g++ -std=gnu++17 \
  -O2 -Wall -Wextra -pthread -mavx2 -msse4.1\
  -I "sdk/cpp/third_party" \
  -I "sdk/cpp/third_party/websocketpp" \
  -I "sdk/cpp/third_party/asio/asio/include" \
  "sdk/cpp/src/client_example_main.cpp" \
  -lssl -lcrypto -ldl \
  -o "${DIST_DIR}/client_example_main"

echo "Build succeeded: ${DIST_DIR}/client_example_main"