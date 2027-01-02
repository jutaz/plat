# Shell-compatible version of the dts build script (bash/sh).
# Build the addon once for the test suite: node/dxf_node.node + node/index.d.ts.
# (node/spike/build.sh targets the retired spike API and is left alone.)
set -e
script_dir=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$script_dir/.." && pwd)
frag=$root/.scratch/dxf-node/typedef
rm -rf $frag && mkdir -p $frag
touch $root/rust/crates/dxf-node/src/lib.rs
(cd $root/rust && NAPI_TYPE_DEF_TMP_FOLDER=$frag cargo build -p dxf-node)
node $root/node/gen-dts.mts $frag/dxf-node $root/node/index.d.ts
cp $root/rust/target/debug/libdxf_node.so $root/node/dxf_node.node
