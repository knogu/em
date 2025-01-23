set -e

cat $1
riscv64-unknown-elf-gcc -Wl,-Ttext=0x0 -nostdlib -march=rv64im -mabi=lp64 -o ~/emu/tmp $1
riscv64-unknown-elf-objcopy -O binary ~/emu/tmp ~/emu/tmp.bin
cargo run ~/emu/tmp.bin
