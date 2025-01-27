set -e

cargo build --manifest-path ~/em/Cargo.toml
riscv64-unknown-elf-gcc -Wl,-Ttext=0x0 -nostdlib -march=rv64im -mabi=lp64 -o ~/em/tmp $1
riscv64-unknown-elf-objcopy -O binary ~/em/tmp ~/em/tmp.bin
if [ -z "$2" ]; then
    ~/em/target/debug/em --file ~/em/tmp.bin
else
    ~/em/target/debug/em --file ~/em/tmp.bin --asm-file $1
fi
