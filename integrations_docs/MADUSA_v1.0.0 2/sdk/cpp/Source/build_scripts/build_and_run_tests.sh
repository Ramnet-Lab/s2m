#!/usr/bin/env bash
# ============================================================
# run_tests.sh - Build and run C++ unit tests (Linux/macOS)
# Mirrors the behavior of the provided Windows batch script.
#
# Usage:
#   chmod +x run_tests.sh
#   ./run_tests.sh
#
# Notes:
# - Requires g++ and OpenSSL development libraries.
# - Optionally set OPENSSL_LIB_DIR to add a custom -L path.
#   Example: OPENSSL_LIB_DIR=/usr/local/opt/openssl/lib ./run_tests.sh
# ============================================================

# Treat unset variables as errors
set -u

TEST_DIR="sdk/cpp/test"
SRC_DIR="sdk/cpp/src"

if ! command -v g++ >/dev/null 2>&1; then
  echo "Error: g++ not found. Please install g++ and ensure it is in your PATH."
  exit 1
fi

# Discover test sources
TEST_SOURCES=()
while IFS= read -r -d '' f; do
  TEST_SOURCES+=("$f")
done < <(find "$TEST_DIR" -type f -name '*.cpp' -print0)

if [ ${#TEST_SOURCES[@]} -eq 0 ]; then
  echo "No test sources found under: $TEST_DIR"
  exit 1
fi

mkdir -p "$TEST_DIR" "build/test"

# Include directories
INCLUDES=(
  -I "$SRC_DIR"
  -I "sdk/cpp/third_party"
  -I "sdk/cpp/third_party/asio/asio/include"
  -I "sdk/cpp/third_party/websocketpp"
  -I "sdk/cpp/third_party/openssl/include"
)

# Libraries
LIBS=(-lssl -lcrypto)
if [[ "$(uname -s)" != "Darwin" ]]; then
  LIBS+=(-ldl)
fi
if [[ -n "${OPENSSL_LIB_DIR:-}" ]]; then
  LIBS=(-L "$OPENSSL_LIB_DIR" "${LIBS[@]}")
fi

# Base compiler/linker flags
BASE_CXXFLAGS=(-std=gnu++17 -O2 -Wall -Wextra -pthread -mavx2 -msse4.1)
CXXFLAGS=("${BASE_CXXFLAGS[@]}")
LDFLAGS=()

# Optional coverage instrumentation
# --coverage is shorthand for -fprofile-arcs -ftest-coverage and adds libgcov at link time.
if [[ "${COVERAGE:-0}" == "1" ]]; then
  # Prefer no optimization and debug info for clearer coverage mapping
  CXXFLAGS+=(-O0 -g --coverage)
  LDFLAGS+=(--coverage)
  echo "Building with coverage instrumentation (gcov)."
fi

# Output executable (no .o suffix)
OUT_BIN="build/test/unit_tests"

echo "Compiling and linking unit tests..."
if ! g++ "${CXXFLAGS[@]}" \
  "${INCLUDES[@]}" \
  "${TEST_SOURCES[@]}" \
  -o "$OUT_BIN" \
  "${LIBS[@]}" \
  "${LDFLAGS[@]}"; then
  echo
  echo "Build failed. Tests not run."
  exit 1
fi

echo
echo "Build succeeded. Running tests..."
"$OUT_BIN"
EXIT_CODE=$?

# If coverage is enabled, gcda/gcno files are generated alongside compiled objects.
# You can later use gcov/lcov/gcovr to extract reports.

exit $EXIT_CODE