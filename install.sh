#!/usr/bin/env bash
set -euo pipefail

die() {
    printf 'Error: %s\n' "$*" >&2
    exit 1
}

step() {
    stage=$1
    printf '\n==> %s\n' "$stage"
}

cd "$(dirname "$0")" || die 'Could not enter the repository directory.'
if [[ $(uname -s) != Darwin ]]; then
    die 'This installer targets macOS. On Linux, use restart.sh with systemd.'
fi

trap 'printf "Error: %s failed.\n" "$stage" >&2' ERR

step 'Check Xcode Command Line Tools'
if ! xcode-select -p >/dev/null 2>&1; then
    xcode-select --install || true
    die 'Finish installing Xcode Command Line Tools in the dialog, then re-run ./install.sh.'
fi

step 'Set up Homebrew'
if [[ $(uname -m) == arm64 ]]; then
    brew_path=/opt/homebrew/bin/brew
else
    brew_path=/usr/local/bin/brew
fi
if command -v brew >/dev/null 2>&1; then
    brew_path=$(command -v brew)
elif [[ ! -x $brew_path ]]; then
    printf 'Homebrew will ask for your Mac password once.\n'
    brew_installer=$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)
    /bin/bash -c "$brew_installer"
    [[ -x $brew_path ]] || die "Homebrew was not installed at $brew_path. Re-run ./install.sh after installing Homebrew."
fi
brew_env=$("$brew_path" shellenv)
eval "$brew_env"

step 'Check Rust 1.89 or newer'
if ! command -v cargo >/dev/null 2>&1 && [[ -f $HOME/.cargo/env ]]; then
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
fi
if ! command -v cargo >/dev/null 2>&1; then
    curl https://sh.rustup.rs -sSf | sh -s -- -y
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
fi
cargo_cmd=(cargo)
rust_version=$(rustc --version)
if [[ ! $rust_version =~ ^rustc[[:space:]]+([0-9]+)\.([0-9]+) ]]; then
    die "Could not read the Rust version: $rust_version"
fi
if (( BASH_REMATCH[1] < 1 || (BASH_REMATCH[1] == 1 && BASH_REMATCH[2] < 89) )); then
    command -v rustup >/dev/null 2>&1 || die 'Rust 1.89 or newer is required. Install a newer Rust toolchain, then re-run ./install.sh.'
    rustup update stable
    cargo_cmd=(rustup run stable cargo)
fi

step 'Check Python 3.10 or newer'
python=python3
python_check='import sys; sys.exit(sys.version_info < (3, 10))'
if ! "$python" -c "$python_check" 2>/dev/null; then
    python="$(brew --prefix python@3.12)/bin/python3.12"
    if [[ ! -x $python ]]; then
        brew install python@3.12
    fi
    "$python" -c "$python_check"
fi

step 'Initialize reference submodule'
if ! GIT_TERMINAL_PROMPT=0 git submodule update --init </dev/null; then
    printf 'Warning: Could not initialize the reference submodule. It is not needed to run s2m.\n' >&2
fi

step 'Build s2m in release mode'
"${cargo_cmd[@]}" build --release
[[ -x target/release/s2m ]] || die 'Build did not produce target/release/s2m. Check the Cargo target directory.'

step 'Install dashboard dependencies'
if ! dashboard/.venv/bin/python -c "import pip; $python_check" 2>/dev/null; then
    "$python" -m venv dashboard/.venv
fi
dashboard/.venv/bin/python -m pip install --quiet --no-input --disable-pip-version-check -r dashboard/requirements.txt
if [[ ! -f dashboard/vendor/cesium/Cesium.js ]]; then
    if ! sh dashboard/tools/fetch_cesium.sh; then
        printf 'Warning: Could not fetch CesiumJS. The 3D map will be unavailable.\n' >&2
    fi
fi

step 'Set up s2m.toml'
if [[ ! -e s2m.toml && ! -L s2m.toml ]]; then
    cp -n s2m.example.toml s2m.toml
fi

printf '\nInstallation complete.\n'
printf 'Edit [medusa] in s2m.toml to configure MEDUSA.\n'
printf 'Add sensors on the dashboard Status tab. They are stored in dashboard/devices.json.\n'
printf 'Run ./start.sh\n'
