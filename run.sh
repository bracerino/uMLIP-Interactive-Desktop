#!/usr/bin/env bash
# Start the interface; options are passed on (see ./run.sh --help).
cd "$(dirname "${BASH_SOURCE[0]}")"
[[ -x target/release/umlip-rust && -f dist/index.html ]] || ./build.sh
exec target/release/umlip-rust "$@"
