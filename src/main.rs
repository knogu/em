use std::cmp::min;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io;
use std::io::prelude::*;
use std::process::exit;
use std::io::{stdout, Write};

use clap::{Arg, Command};
use regex::Regex;

pub const DRAM_SIZE: u64 = 1024 * 1024;
const REG_NAMES: [&str; 32] = [
    "x0", "ra", "sp", "gp", "tp", "t0", "t1", "t2", "fp", "s1", "a0",
    "a1", "a2", "a3", "a4", "a5", "a6", "a7", "s2", "s3", "s4", "s5",
    "s6", "s7", "s8", "s9", "s10", "s11", "t3", "t4", "t5", "t6",
];

struct Emu {
    prev_regs: [i64; 32],
    regs: [i64; 32],
    pc: i64,
    prev_mem: Vec<u8>,
    mem: Vec<u8>,
}

impl Emu {
    fn new(code: Vec<u8>) -> Self {
        let mut regs: [i64;32] = [0; 32];
        regs[2] = DRAM_SIZE as i64;
        let mut mem = vec![0; DRAM_SIZE as usize];
        for (i, byte) in code.iter().enumerate() {
            mem[i] = *byte;
        }

        Self {
            prev_regs: [0;32],
            regs,
            pc: 0,
            prev_mem: vec![],
            mem,
        }
    }

    /// Print values in all registers (x0-x31).
    pub fn dump_registers(&self) {
        for i in 0..32 {
            println!("{}: {}", REG_NAMES[i], self.regs[i]);
        }
        println!("pc (next code): {}", self.pc);
        println!("pc/4: {}", self.pc/4);
    }

    pub fn dump_registers_diff(&self) {
        for i in 0..32 {
            if self.prev_regs[i] != self.regs[i] {
                println!("{}: {} -> {}", REG_NAMES[i], self.prev_regs[i] ,self.regs[i]);
            }
        }
    }

    pub fn dump_registers_diff_n(&self, prev: [i64;32]) {
        for i in 0..32 {
            if prev[i] != self.regs[i] {
                println!("{}: {} -> {}", REG_NAMES[i], prev[i] ,self.regs[i]);
            }
        }
    }

    pub fn registers_diff_n(&self, prev: [i64;32]) -> String {
        let mut str_ls = vec![];
        for i in 0..32 {
            if prev[i] != self.regs[i] {
                let cur = format!("{}: {} -> {}", REG_NAMES[i], prev[i] ,self.regs[i]);
                str_ls.push(cur);
            }
        }
        str_ls.join(", ")
    }

    /// Get an instruction from the dram.
    fn fetch(&self) -> Option<u32> {
        let index = self.pc as usize;
        let mut res = 0;
        for i in 0..4 {
            if let Some(m) = self.mem.get(index + i) {
                res |= (*m as u32) << (8 * i)
            } else {
                return None
            }
        }
        Some(res)
    }

    fn load8_opt(&self, addr: u64) -> Option<u8> {
        self.mem.get(addr as usize).copied()
    }

    fn load8(&self, addr: u64) -> u8 {
        self.mem[addr as usize]
    }

    fn load32(&self, addr: u64) -> u32 {
        let mut res: u32 = 0;
        for i in 0..4 {
            let j = (i*8) as u32;
            res |= (self.load8(addr + i).wrapping_shl(j)) as u32;
        }
        res
    }

    fn load32_opt(&self, addr: u64) -> Option<u32> {
        let mut res: u32 = 0;
        for i in 0..4 {
            let j = (i*8) as u32;
            if let Some(m) = self.load8_opt(addr + i) {
                res |= (m.wrapping_shl(j)) as u32;
            } else {
                return None
            }
        }
        Some(res)
    }

    fn load64(&self, addr: u64) -> i64 {
        let mut res: u64 = 0;
        for i in 0..8 {
            let j = (i*8) as u32;
            let cur: u64 = self.load8(addr + i) as u64;
            res |= cur.wrapping_shl(j);
        }
        res as i64
    }

    fn load64_opt(&self, addr: u64) -> Option<i64> {
        let mut res: u64 = 0;
        for i in 0..8 {
            let j = (i*8) as u32;
            if let Some(m) = self.load8_opt(addr + i) {
                let cur: u64 = m as u64;
                res |= cur.wrapping_shl(j);
            } else {
                return None
            }
        }
        Some(res as i64)
    }

    fn store8(&mut self, addr: u64, val: u8) {
        self.mem[addr as usize] = val;
    }

    fn store32(&mut self, addr: u64, val: u32) {
        for i in 0..4 {
            self.store8(addr + i, ((val >> (i*8)) & 0xff) as u8);
        }
    }

    fn store64(&mut self, addr: u64, val: i64) {
        for i in 0..8 {
            self.store8(addr + i, ((val >> (i*8)) & 0xff) as u8);
        }
    }

    fn dump32(&self, inst: u32) {
        for i in (0..32).rev() {
            if ((inst >> i) & 1) == 1 {
                print!("1");
            } else {
                print!("0");
            }
            if 0 < i && i % 4 == 0 {
                print!(" ");
            }
        }
        println!();
    }

    fn dump64(&self, inst: u64) {
        for i in (0..64).rev() {
            if ((inst >> i) & 1) == 1 {
                print!("1");
            } else {
                print!("0");
            }
            if 0 < i && i % 4 == 0 {
                print!(" ");
            }
        }
        println!();
    }

    fn dump_stack(&self) {
        for addr in (((self.regs[2] as u64) -1)..DRAM_SIZE).rev() {
            print!("{:?}    ", addr);
            let val = self.mem.get(addr as usize).unwrap();
            for i in (0..8).rev() {
                if (val >> i) & 1 == 1 {
                    print!("1");
                } else {
                    print!("0");
                }
            }
            if addr == self.regs[8] as u64 {
                print!("  <- fp")
            }
            println!();
        }
    }

    pub fn dump_stack_diff(&self, prev_sp: i64, sp: i64, prev_mem: &Vec<u8>, mem: &Vec<u8>) {
        let min_addr = min(prev_sp, sp);
        for addr in ((min_addr as u64)..DRAM_SIZE).rev() {
            let addr_ = addr as usize;
            // if prev_mem[addr_] != mem[addr_] {
                print!("{:?}    ", addr);
                if addr_ < prev_sp as usize {
                    print!("--------");
                } else {
                    let prev_val = prev_mem.get(addr as usize).unwrap();
                    for i in (0..8).rev() {
                        if (prev_val >> i) & 1 == 1 {
                            print!("1");
                        } else {
                            print!("0");
                        }
                    }
                }
                
                print!(" -> ");

                if addr_ < sp as usize {
                    print!("--------");
                } else {
                    let val = mem.get(addr as usize).unwrap();
                    for i in (0..8).rev() {
                        if (val >> i) & 1 == 1 {
                            print!("1");
                        } else {
                            print!("0");
                        }
                    }
                } 
                
                if addr == self.regs[8] as u64 {
                    print!("  <- fp")
                }
                println!();
            // }
        }
    }

    /// Execute an instruction after decoding.
    fn execute(&mut self, inst: u32) -> Result<(), String>{
        let opcode = inst & 0x7f;
        let rd = ((inst >> 7) & 0x1f) as usize;
        let rs1 = ((inst >> 15) & 0x1f) as usize;
        let rs2 = ((inst >> 20) & 0x1f) as usize;
        let funct3 = (inst >> 12) & 0x7;
        let funct7 = (inst >> 25) & 0x7f;

        // Emulate that register x0 is hardwired with all bits equal to 0.
        self.regs[0] = 0;

        // self.dump32(inst);

        match opcode {
            0b0000011 => {
                let imm = ((inst & 0xfff00000) as i32 as i64 >> 20) as u64;
                match funct3 {
                    2 => {
                        println!("done: lw, {}, {}({})", REG_NAMES[rd], imm, REG_NAMES[rs1]);
                        if let Some(v) = self.load32_opt((self.regs[rs1]) as u64 + imm) {
                            self.regs[rd] = v as i64;
                        } else {
                            return Err("fetching failed".to_string())
                        }
                    }
                    3 => {
                        println!("done: ld {}, {}({})", REG_NAMES[rd], imm, REG_NAMES[rs1]);
                        if let Some(v) = self.load64_opt((self.regs[rs1]) as u64 + imm) {
                            self.regs[rd] = v;
                        } else {
                            return Err("fetching failed".to_string())
                        }
                    }
                    _ => {todo!()}
                }
            }
            0x13 => {
                let mut imm = (inst & 0xfff00000) >> 20;
                if (inst >> 31) & 1 == 1 {
                    imm |= 0b11111111111111111111000000000000;
                }
                let imm = imm as i32;
                match funct3 {
                    0 => {
                        // Print unless nop (todo?: introduce an option to always print)
                        if !(rd == 0 && rs1 == 0 && imm == 0) {
                            println!("done: addi {}, {}, {}", REG_NAMES[rd], REG_NAMES[rs1], imm);
                        }
                        self.regs[rd] = self.regs[rs1] + (imm as i64);
                    }
                    0b100 => {
                        println!("done: xori {}, {}, {}", REG_NAMES[rd], REG_NAMES[rs1], imm);
                        self.regs[rd] = self.regs[rs1] ^ (imm as i64);
                    }
                    _ => {unreachable!()}
                }
            }
            0b0100011 => {
                let mut a = inst & 0b11111110000000000000000000000000;
                a >>= 20;
                let mut b = inst & 0b00000000000000000000111110000000;
                b >>= 7;
                let mut imm = a | b;
                if (inst >> 31) & 1 == 1 {
                    imm |= 0b11111111111111111111000000000000;
                }
                let imm = imm as i32;
                let addr = (self.regs[rs1] + (imm as i64)) as u64;
                match funct3 {
                    0 => {
                        self.store8(addr, self.regs[rs2] as u8);
                    }
                    2 => {
                        println!("done: sw {}, {}({})", REG_NAMES[rs2], imm, REG_NAMES[rs1]);
                        self.store32(addr, self.regs[rs2] as u32);
                    }
                    3 => {
                        println!("done: sd {}, {}({})", REG_NAMES[rs2], imm, REG_NAMES[rs1]);
                        self.store64(addr, self.regs[rs2]);
                    }
                    _ => {todo!()}
                }
            }
            0b0110011 => {
                if funct3 == 0 && funct7 == 0 {
                    println!("done: add {}, {}, {}", REG_NAMES[rd], REG_NAMES[rs1], REG_NAMES[rs2]);
                    self.regs[rd] = self.regs[rs1].wrapping_add(self.regs[rs2]);
                } else if funct3 == 0 && funct7 == 32 {
                    println!("done: sub {}, {}, {}", REG_NAMES[rd], REG_NAMES[rs1], REG_NAMES[rs2]);
                    self.regs[rd] = self.regs[rs1].wrapping_sub(self.regs[rs2]);
                } else if funct3 == 0 && funct7 == 1 {
                    println!("done: mul {}, {}, {}", REG_NAMES[rd], REG_NAMES[rs1], REG_NAMES[rs2]);
                    self.regs[rd] = self.regs[rs1].wrapping_mul(self.regs[rs2]);
                } else if funct3 == 4 && funct7 == 1 {
                    println!("done: div {}, {}, {}", REG_NAMES[rd], REG_NAMES[rs1], REG_NAMES[rs2]);
                    self.regs[rd] = self.regs[rs1].wrapping_div(self.regs[rs2]);
                } else if funct3 == 0b010 && funct7 == 0 {
                    println!("done: slt {}, {}, {}", REG_NAMES[rd], REG_NAMES[rs1], REG_NAMES[rs2]);
                    self.regs[rd] = if self.regs[rs1] < self.regs[rs2] {1} else {0};
                } else if funct3 == 0b110 && funct7 == 0 {
                    println!("done: or {}, {}, {}", REG_NAMES[rd], REG_NAMES[rs1], REG_NAMES[rs2]);
                    self.regs[rd] = self.regs[rs1] | self.regs[rs2];
                }
            }
            0b1100011 => {
                let mut imm = (inst & 0x80000000) as i64;
                imm >>= 19;
                imm = imm | ((inst & 0x80) << 4) as i64 | ((inst >> 20) & 0x7e0) as i64 | ((inst >> 7) & 0x1e) as i64;
                if funct3 == 0 {
                    println!("done: beq {}, {}, {}", REG_NAMES[rs1], REG_NAMES[rs2], imm);
                    if self.regs[rs1] == self.regs[rs2] {
                        self.pc = self.pc.wrapping_add(imm -4);
                    }
                } else if funct3 == 1 {
                    println!("done: bne {}, {}, {}", REG_NAMES[rs1], REG_NAMES[rs2], imm);
                    if self.regs[rs1] != self.regs[rs2] {
                        self.pc = self.pc.wrapping_add(imm -4);
                    }
                }
            }
            0b1100111 => {
                let mut imm = inst & 0b11111111111000000000000000000000;
                imm >>= 19;
                let mut imm = imm as u64;
                if (inst >> 31) == 1 {
                    imm |= 0b1111111111111111111111111111111111111111111111111111000000000000;
                }
                let imm = imm as i64;
                let mut addr = self.regs[rs1] + imm;
                addr &= 0b0;
                self.regs[rd] = self.pc + 4;
                self.pc = addr - 4;
            }
            0b1101111 => {
                self.regs[rd] = self.pc;
                let mut a = inst & 0b10000000000000000000000000000000;
                a >>= 31;
                let mut b = inst & 0b01111111111000000000000000000000;
                b >>= 20;
                let mut c = inst & 0b00000000000100000000000000000000;
                c >>= 9;
                let d = inst & 0b00000000000011111111000000000000;
                let mut imm: u64 = (a | b | c | d) as u64;
                if a == 1 {
                    imm |= 0b1111111111111111111111111111111111111111111100000000000000000000;
                    imm ^= 1;
                }
                let imm = imm as i64;
                println!("done: jal {}, {} (abs: {})", REG_NAMES[rd], imm, self.pc + imm - 4);
                self.pc = self.pc + imm - 4;
            }
            _ => {
                dbg!(format!("not implemented yet: opcode {:#x}, pc: {}", opcode, self.pc));
            }
        }
        Ok(())
    }
}

fn ask(prompt: Option<String>) -> String {
    let mut input = String::new();
    if let Some(p) = prompt {
        print!("{}", p);
    } else {
        print!("> ");
    }
    stdout().flush().unwrap();
    io::stdin().read_line(&mut input).expect("failed to read");
    return input.trim_end().to_owned();
}

fn main() -> io::Result<()> {
    let matches = Command::new("rcc")
        .arg(
            Arg::new("file")
                .long("file")
                .value_name("FILE")
                .help("path of the target binary file")
                .required(true),
        )
        .arg(
            Arg::new("asm-file")
                .long("asm-file")
                .value_name("ASM_FILE")
                .help("asm file ")
                .required(false),
        )
        .get_matches();
    let filepath = matches.get_one::<String>("file").unwrap();
    let mut bin_file = File::open(filepath)?;
    let mut code = Vec::new();
    bin_file.read_to_end(&mut code)?;

    let mut original_asm_code: Vec<String> = Vec::new();
    let mut asm_code: Vec<String> = Vec::new();
    let mut blank_lines_sum: Vec<usize> = Vec::new();
    let label_re = Regex::new(r"^[^#]*:").unwrap();
    let comment_only_re = Regex::new(r"^#").unwrap();
    let double_sharp_re = Regex::new(r"##(.*?)(#|$)").unwrap();
    let pseudo_with_2_insts = Regex::new(r"(.*push.*)|(.*pop.*)").unwrap();
    let pseudo_with_3_insts = Regex::new(r"(.*pusho.*)|(.*pushi.*)").unwrap();
    let mut break_point_lines: HashSet<u64> = HashSet::new();
    let mut blank_lines_cnt = 0;
    let mut bin_line_to_original_asm_line = HashMap::new();
    let mut cur_bin_line = 0;
    if let Some(filepath) = matches.get_one::<String>("asm-file") {
        let asm_file = File::open(filepath)?;
        let lines = io::BufReader::new(asm_file).lines();
        for (i, l) in lines.map_while(Result::ok).enumerate() {
            if double_sharp_re.is_match(&l) {
                break_point_lines.insert(asm_code.len().try_into().unwrap());
            }

            original_asm_code.push(l.to_string());
            if label_re.is_match(&l) || comment_only_re.is_match(&l) {
                blank_lines_cnt += 1;
            } else {
                asm_code.push(l.to_string());
                blank_lines_sum.push(blank_lines_cnt);

                bin_line_to_original_asm_line.insert(cur_bin_line, i);
                cur_bin_line += 1;
            }
            
            if pseudo_with_3_insts.is_match(&l) {
                asm_code.push("".to_string());
                asm_code.push("".to_string());
                original_asm_code.push("".to_string());
                original_asm_code.push("".to_string());
                blank_lines_sum.push(blank_lines_cnt);
                blank_lines_sum.push(blank_lines_cnt);

                bin_line_to_original_asm_line.insert(cur_bin_line, i);
                cur_bin_line += 1;
                bin_line_to_original_asm_line.insert(cur_bin_line, i);
                cur_bin_line += 1;
            } else if pseudo_with_2_insts.is_match(&l) {
                asm_code.push("".to_string());
                original_asm_code.push("".to_string());
                blank_lines_sum.push(blank_lines_cnt);

                bin_line_to_original_asm_line.insert(cur_bin_line, i);
                cur_bin_line += 1;
            }
            
        }
    }
    eprintln!("break_lines_sum (): {:?}", blank_lines_sum);
    eprintln!("break_lines_sum (109): {:?}", blank_lines_sum.get(109));

    for (i, l) in original_asm_code.iter().enumerate() {
        println!("{}: {}", i, l);
    }

    let mut emu = Emu::new(code);
    
    let mut is_stepping = false;

    let mut reg_stack = vec![];
    let opening_tag_re = Regex::new(r"#<").unwrap();
    let closing_tag_re = Regex::new(r"#</").unwrap();

    while emu.pc < emu.mem.len() as i64 {
        let inst;
        if let Some(i) = emu.fetch() {
            inst = i;
        } else {
            eprintln!("inst fetch failed. terminating...");
            break;
        }

        let mut is_closing_tag = false;
        if !asm_code.is_empty() {
            if let Some(code) = asm_code.get((emu.pc/4) as usize) {
                if closing_tag_re.is_match(code) {
                    println!("closing... {}", emu.pc/4);
                    is_closing_tag = true;
                } else if opening_tag_re.is_match(code) {
                    println!("opening... {}", emu.pc/4);
                    reg_stack.push(emu.regs);
                }

                if emu.pc == 0 || is_stepping || break_point_lines.contains(&((emu.pc/4) as u64)) {
                    println!("\n\nnext: {:?}", code);
                    loop {
                        match ask(None).as_str() {
                            "b" => {
                                let n = ask(Some("line >".to_string())).parse().unwrap();
                                break_point_lines.insert(n);
                            }
                            "reg" => {
                                emu.dump_registers();
                            }
                            "regd" => {
                                emu.dump_registers_diff();
                            }
                            // "regn" => {
                            //     emu.dump_registers_diff_n(n_prev_regs);
                            // }
                            "st" => {
                                emu.dump_stack();
                            }
                            "std" => {
                                emu.dump_stack_diff(emu.prev_regs[2], emu.regs[2], &emu.prev_mem, &emu.mem);
                            }
                            // "stdn" => {
                            //     emu.dump_stack_diff(n_prev_regs[2], emu.regs[2], &n_prev_mem, &emu.mem);
                            // }
                            "next" => {
                                println!("next: {:?}", code);
                            }
                            // "n" => { // run until the end of # is found
                            //     during_n = true;
                            //     let cap = comment_re.captures_iter(code).next().unwrap();
                            //     n_now = cap[1].to_string();
                            //     n_prev_mem = emu.mem.clone();
                            //     for i in 0..32 {
                            //         n_prev_regs[i] = emu.regs[i];
                            //     }
                            //     break;
                            // }
                            "s" => {
                                is_stepping = true;
                                break;
                            }
                            "c" => {
                                is_stepping = false;
                                break;
                            }
                            _ => {println!("unknown command");}
                        }
                        println!();
                    }
                }
            } else {
                println!("fetching code failed");
            }
        } 
        
        // save the state
        for i in 0..32 {
            emu.prev_regs[i] = emu.regs[i];
        }
        emu.prev_mem = emu.mem.clone();

        let res = emu.execute(inst);
        if res.is_err() {
            let idx = (emu.pc/4) as usize;
            eprintln!("execution err at pc {}", emu.pc);
            eprintln!("execution err at idx {}", idx + 1);
            eprintln!("execution err at blank_lines_sum.get(idx).unwrap()) {}", blank_lines_sum.get(idx).unwrap());
            eprintln!("execution err at line {}", bin_line_to_original_asm_line.get(&idx).unwrap() + 1);
            if let Some(c) = asm_code.get_mut(idx) {
                eprintln!("inst: {}", c);
            }
            if let Some(c) = original_asm_code.get_mut(idx + blank_lines_sum.get(idx).unwrap()) {
                eprintln!("inst: {}", c);
            }
            break;
        }

        if is_closing_tag {
            let prev = reg_stack.pop().unwrap();
            emu.dump_registers_diff_n(prev);
            let idx = (emu.pc/4) as usize;
            if let Some(c) = asm_code.get_mut(idx) {
                let c_: String = c.to_string();
                let diff: String = emu.registers_diff_n(prev);
                *c = [c_, diff].join(" ");
            }
        
            if let Some(c) = original_asm_code.get_mut(idx + blank_lines_sum.get(idx).unwrap()) {
                let c_: String = c.to_string();
                let diff: String = emu.registers_diff_n(prev);
                
                *c = [c_, diff].join(" ");
            }
        }
        
        emu.pc += 4;


        if emu.pc == 0 {
            break;
        }
    }
    emu.dump_registers();

    let mut file = File::create("output.txt")?;
    for line in asm_code {
        if line.is_empty() {
            continue;
        }
        writeln!(file, "{}", line)?;
    }

    let mut file = File::create("tmp-regs.s")?;
    for line in original_asm_code {
        if line.is_empty() {
            continue;
        }
        writeln!(file, "{}", line)?;
    }

    exit(emu.regs[10] as i32);
}
