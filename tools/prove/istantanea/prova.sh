#!/bin/sh
# Prova della fotografia dei dischi (kernel/src/istantanea.rs). Uso: tools/prove/istantanea/prova.sh
set -e
cd "$(dirname "$0")/../../.."
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkdir "$T/src"
printf '[package]\nname="prova"\nversion="0.0.0"\nedition="2024"\n[[bin]]\nname="prova"\npath="%s"\n[dependencies]\nspin="0.9"\n' "$PWD/tools/prove/istantanea/prova.rs" > "$T/Cargo.toml"
cd "$T" && cargo run -q --release --target x86_64-unknown-linux-gnu
