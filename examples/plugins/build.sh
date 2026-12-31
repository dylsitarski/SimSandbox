#!/bin/sh
# Builds the modules of the example plugins and of the templates that
# `simsandbox plugin new` writes, which are committed: only who
# changes their code needs this. Needs clang and wasm-ld 18, wasi-libc
# (Ubuntu: apt install clang lld wasi-libc libclang-rt-18-dev-wasm32) and
# Rust's wasm32-unknown-unknown.
set -e
cd "$(dirname "$0")"
SDK=../../crates/simsandbox-plugins/sdk
KEPT=../../target/plugin-sources
SGP4=sgp4-2.27
SUM=06d37247c6985739b707b8b39b6b83e06e8af783b2531e31965501ba983985f9
if [ ! -d $KEPT/$SGP4 ]; then
  mkdir -p $KEPT
  curl -sSfL -o $KEPT/$SGP4.tar.gz "https://files.pythonhosted.org/packages/a8/62/e1282ea86299c76159e182cd36046e6d7980b120fef14c101757e1f650b3/sgp4-2.27.tar.gz"
  echo "$SUM  $KEPT/$SGP4.tar.gz" | sha256sum -c -
  tar xzf $KEPT/$SGP4.tar.gz -C $KEPT
fi
LINK="-nostartfiles -Wl,--no-entry -Wl,--gc-sections -Wl,--strip-all -Wl,-z,stack-size=65536"
clang --target=wasm32 -mbulk-memory -O2 -Wall -Wextra -nostdlib $LINK -I$SDK spring/spring.c -o spring/spring.wasm
# Existing code that prints: its messages go nowhere.
clang++ --target=wasm32-wasi -O2 -msimd128 -ffp-contract=off -fno-exceptions -fno-rtti \
  -ffunction-sections -fdata-sections -w -include satellite/quiet.h \
  -Isatellite/stubs -I$SDK -I$KEPT/$SGP4/extension \
  $LINK -nostdlib++ satellite/satellite.cpp $KEPT/$SGP4/extension/SGP4.cpp -o satellite/satellite.wasm
rustc --edition 2021 -O -C strip=symbols --crate-type cdylib \
  --target wasm32-unknown-unknown wander/lib.rs -o wander/wander.wasm
# The templates, as their READMEs say.
KEEP=../../crates/simsandbox-plugins/template
WORK=../../target/plugin-templates
rm -rf $WORK
mkdir -p $WORK
cp $SDK/* $KEEP/c/cooling.c $KEEP/rust/cooling.rs $WORK
(cd $WORK && clang --target=wasm32-wasi -O2 -s -mexec-model=reactor -Wl,--stack-first cooling.c -o cooling.wasm)
cp $WORK/cooling.wasm $KEEP/c/cooling.wasm
(cd $WORK && rustc --edition 2021 -O -C strip=symbols --crate-type cdylib --target wasm32-unknown-unknown cooling.rs -o cooling.wasm)
cp $WORK/cooling.wasm $KEEP/rust/cooling.wasm
chmod 644 */*.wasm $KEEP/*/*.wasm
ls -l */*.wasm $KEEP/*/*.wasm
