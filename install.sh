#!/usr/bin/env bash
# s2m installer for macOS. Checks what this Mac needs, explains what is
# missing, installs it (asking for your Mac password where macOS requires it),
# then builds s2m and sets up the dashboard. Safe to re-run.
set -euo pipefail

die() {
    printf '\nError: %s\n' "$*" >&2
    exit 1
}

stage='Start'
step() {
    stage=$1
    printf '\n==> %s\n' "$stage"
}

cd "$(dirname "$0")" || die 'Could not enter the repository directory.'
if [[ $(uname -s) != Darwin ]]; then
    die 'This installer targets macOS. On Linux, use restart.sh with systemd.'
fi

trap 'printf "Error: %s failed.\n" "$stage" >&2' ERR

python_check='import sys; sys.exit(sys.version_info < (3, 10))'
if [[ $(uname -m) == arm64 ]]; then
    brew_path=/opt/homebrew/bin/brew
else
    brew_path=/usr/local/bin/brew
fi
if command -v brew >/dev/null 2>&1; then
    brew_path=$(command -v brew)
fi
if [[ -f $HOME/.cargo/env ]]; then
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
fi

# --- Check prerequisites -----------------------------------------------------

have_xcode() { xcode-select -p >/dev/null 2>&1; }
have_brew() { [[ -x $brew_path ]]; }
rust_run=()
rust_ok() {
    ${rust_run[@]+"${rust_run[@]}"} cargo --version >/dev/null 2>&1 || return 1
    [[ $(${rust_run[@]+"${rust_run[@]}"} rustc --version 2>/dev/null) =~ ^rustc[[:space:]]+([0-9]+)\.([0-9]+) ]] || return 1
    (( BASH_REMATCH[1] > 1 || (BASH_REMATCH[1] == 1 && BASH_REMATCH[2] >= 89) ))
}
find_python() {
    local candidate
    for candidate in python3 "$(dirname "$brew_path")/python3"; do
        # /usr/bin/python3 is a stub that opens the Xcode tools dialog when they are missing.
        if ! have_xcode && [[ $(command -v "$candidate" 2>/dev/null) == /usr/bin/python3 ]]; then
            continue
        fi
        if command -v "$candidate" >/dev/null 2>&1 && "$candidate" -c "$python_check" 2>/dev/null; then
            command -v "$candidate"
            return 0
        fi
    done
    return 1
}

step 'Check prerequisites'
need_xcode=0 need_brew=0 need_rust=0 need_python=0
python=''
if have_xcode; then echo '  ok       Xcode Command Line Tools'; else need_xcode=1; echo '  MISSING  Xcode Command Line Tools (compilers, git)'; fi
if rust_ok; then echo "  ok       $(rustc --version)"; else need_rust=1; echo '  MISSING  Rust 1.89 or newer'; fi
if python=$(find_python); then
    echo "  ok       $("$python" --version) ($python)"
else
    need_python=1
    echo '  MISSING  Python 3.10 or newer'
    if have_brew; then echo '  ok       Homebrew'; else need_brew=1; echo '  MISSING  Homebrew (needed to install Python)'; fi
fi

if (( need_xcode + need_brew + need_rust + need_python > 0 )); then
    printf '\nThis Mac is missing the items above. The installer will now install them:\n'
    (( need_xcode )) && echo '  - Xcode Command Line Tools: macOS opens a dialog. Click "Install" and accept the license.'
    (( need_brew )) && echo '  - Homebrew: needs your Mac login password (the one you unlock this Mac with). Your account must be an administrator.'
    (( need_python )) && echo '  - Python 3, through Homebrew. No password needed.'
    (( need_rust )) && echo '  - Rust, through rustup, into your home folder. No password needed.'
    printf '\nInstall them now? [Y/n] '
    read -r answer || answer=n
    [[ -z $answer || $answer == [Yy]* ]] || die 'Cancelled. Nothing was installed. Re-run ./install.sh when ready.'
fi

# --- Install what is missing ---------------------------------------------------

if (( need_xcode )); then
    step 'Install Xcode Command Line Tools'
    if ! xcode_out=$(xcode-select --install 2>&1) && [[ $xcode_out != *already* ]]; then
        die "Could not start the Xcode Command Line Tools install: $xcode_out
Install them with 'xcode-select --install' or from https://developer.apple.com/download/all/, then re-run ./install.sh."
    fi
    echo 'A macOS dialog has opened. Click "Install", accept the license and wait for it to finish.'
    echo 'This window continues by itself when the install is done (it can take 5 to 20 minutes).'
    waited=0
    until have_xcode; do
        (( waited >= 3600 )) && die 'Xcode Command Line Tools did not finish within an hour. Install them, then re-run ./install.sh.'
        sleep 10
        waited=$((waited + 10))
    done
    echo 'Xcode Command Line Tools installed.'
fi

if (( need_brew )); then
    step 'Install Homebrew'
    [[ " $(id -Gn) " == *" admin "* ]] \
        || die 'Homebrew needs an administrator account. Ask an admin to install Homebrew (https://brew.sh), then re-run ./install.sh.'
    echo 'Enter your Mac login password when asked. Nothing shows while you type; press Return when done.'
    sudo -v || die 'The password was not accepted. Re-run ./install.sh to try again.'
    brew_installer=$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh) \
        || die 'Could not download the Homebrew installer. Check the internet connection and re-run ./install.sh.'
    NONINTERACTIVE=1 /bin/bash -c "$brew_installer"
    have_brew || die "Homebrew was not installed at $brew_path. Re-run ./install.sh."
fi
if have_brew; then
    brew_env=$("$brew_path" shellenv)
    eval "$brew_env"
fi

if (( need_python )); then
    step 'Install Python 3'
    HOMEBREW_NO_ASK=1 brew install python
    python=$(find_python) || die 'Python 3.10 or newer is still not available after installing Homebrew python.'
fi

if (( need_rust )); then
    step 'Install Rust'
    if command -v rustup >/dev/null 2>&1; then
        rustup update stable
        rust_run=(rustup run stable)
    else
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | RUSTUP_INIT_SKIP_PATH_CHECK=yes sh -s -- -y
        # shellcheck disable=SC1091
        . "$HOME/.cargo/env"
    fi
    rust_ok || die "Rust 1.89 or newer is still not available ($(${rust_run[@]+"${rust_run[@]}"} rustc --version 2>/dev/null || echo 'rustc not found')). Run 'rustup update stable', then re-run ./install.sh."
fi

# --- Build and set up ----------------------------------------------------------

step 'Initialize reference submodule'
if ! GIT_TERMINAL_PROMPT=0 git submodule update --init </dev/null; then
    printf 'Warning: Could not initialize the reference submodule. It is not needed to run s2m.\n' >&2
fi

step 'Build s2m in release mode'
${rust_run[@]+"${rust_run[@]}"} cargo build --release
[[ -x target/release/s2m ]] || die 'Build did not produce target/release/s2m. Check the Cargo target directory.'

step 'Install dashboard dependencies'
if ! dashboard/.venv/bin/python -c "import pip; $python_check" 2>/dev/null; then
    rm -rf dashboard/.venv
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
    echo 'Created s2m.toml from s2m.example.toml.'
else
    echo 's2m.toml already exists; left unchanged.'
fi

printf '\nInstallation complete.\n'
printf 'Edit [medusa] in s2m.toml to configure MEDUSA.\n'
printf 'Add sensors on the dashboard Status tab. They are stored in dashboard/devices.json.\n'
printf 'Run ./start.sh\n'
