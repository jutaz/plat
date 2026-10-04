#!/bin/zsh
# Build the addon, regenerate index.d.ts, copy the .so as dxf_node.node.
set -e
root=${0:A:h:h:h}
frag=$root/.scratch/dxf-node/typedef
rm -rf $frag && mkdir -p $frag
touch $root/rust/crates/dxf-node/src/lib.rs
(cd $root/rust && NAPI_TYPE_DEF_TMP_FOLDER=$frag cargo build -p dxf-node)
node $root/node/spike/gen-dts.mts $frag/dxf-node $root/node/spike/index.d.ts
cp $root/rust/target/debug/libdxf_node.so $root/node/spike/dxf_node.node
