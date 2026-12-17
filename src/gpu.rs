//! Optional CLI-only child process. No HTTP or MCP input can select a program.
//! A failed block does not advance the cursor. See docs/gpu.md for the wire ABI.
use crate::{
    fast::Draw,
    prefilter::{Prefilter, ShopDraw},
    rng::{SeedBlock, hash},
};
use std::{
    io::{Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    time::Duration,
};

pub(crate) const MAX_SEEDS: usize = 1 << 20;
const MAGIC: u64 = 0x31464c53;
const REPLY: u32 = 0x314d4c53;
type Job = [u64; 32];
type Bits = Vec<u32>;

struct Program {
    draws: Vec<Draw>,
    shops: Vec<ShopDraw>,
}

impl Program {
    fn packet(&self, id: u32, block: SeedBlock, n: usize) -> Job {
        let (prefix, suffix) = block.parts();
        let mut job = [0; 32];
        job[..8].copy_from_slice(&[
            MAGIC,
            u64::from(id),
            prefix,
            suffix as u64,
            n as u64,
            self.draws.len() as u64,
            self.shops.len() as u64,
            hash("up_front"),
        ]);
        let mut fields = job[8..].chunks_exact_mut(3);
        for d in &self.draws {
            fields
                .next()
                .unwrap()
                .copy_from_slice(&[d.shift, d.lo, d.size]);
        }
        for s in &self.shops {
            fields.next().unwrap().copy_from_slice(&[
                s.draw as u64,
                s.len as u64 | (u64::from(s.slots) << 8) | (u64::from(s.rounded) << 11),
                s.mask,
            ]);
        }
        job
    }
    fn cpu(&self, h: u64) -> bool {
        self.draws.iter().all(|d| d.accepts(h)) && crate::prefilter::shop_checks(&self.shops, h)
    }
}

pub(crate) struct Worker {
    child: Child,
    send: SyncSender<Job>,
    recv: Receiver<Result<Bits, String>>,
    program: Program,
    id: u32,
    verify: bool,
}
impl Drop for Worker {
    fn drop(&mut self) {
        // Do not wait for an unresponsive program to voluntarily close stdio.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn exchange(input: &mut impl Write, output: &mut impl Read, job: Job) -> Result<Bits, String> {
    let mut buf = [0; 256];
    for (word, slot) in job.iter().zip(buf.chunks_exact_mut(8)) {
        slot.copy_from_slice(&word.to_le_bytes());
    }
    input
        .write_all(&buf)
        .and_then(|_| input.flush())
        .map_err(|_| "无法写入计算任务")?;
    let mut header = [0u8; 16];
    output
        .read_exact(&mut header)
        .map_err(|_| "未收到完整的响应头")?;
    let [reply, id, count, status] = header
        .as_chunks::<4>()
        .0
        .first_chunk::<4>()
        .unwrap()
        .map(u32::from_le_bytes);
    if reply != REPLY || id != job[1] as u32 || count != job[4] as u32 || status != 0 {
        return Err("响应协议、序号、数量或设备状态不符".into());
    }
    // Only our own request controls the allocation. Padding bits must be zero.
    let mut raw = vec![0u8; (job[4] as usize).div_ceil(32) * 4];
    output
        .read_exact(&mut raw)
        .map_err(|_| "候选位图接收不完整")?;
    let words: Bits = raw
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(u32::from_le_bytes)
        .collect();
    if count % 32 != 0 && words.last().unwrap() >> (count % 32) != 0 {
        return Err("候选位图越界".into());
    }
    Ok(words)
}
impl Worker {
    pub fn start(path: &Path, filter: &Prefilter, verify: bool) -> Result<Self, String> {
        let (draws, shops) = filter.device_checks();
        if draws.is_empty() && shops.is_empty() {
            return Err("当前条件没有支持的 GPU 必要条件".into());
        }
        let path = path.canonicalize().map_err(|_| "找不到指定的 GPU 程序")?;
        if !path.is_file() {
            return Err("GPU 程序路径必须指向文件".into());
        }
        #[cfg(windows)]
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Err("Windows 计算程序需为 .exe 文件".into());
        }
        let mut cmd = Command::new(path);
        cmd.env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for name in [
            "PATH",
            "SystemRoot",
            "WINDIR",
            "HOME",
            "TMP",
            "TEMP",
            "TMPDIR",
            "CUDA_VISIBLE_DEVICES",
        ] {
            if let Some(value) = std::env::var_os(name) {
                cmd.env(name, value);
            }
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("无法启动计算程序（{}）", e.kind()))?;
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let (send, rx) = sync_channel(1);
        let (tx, recv) = sync_channel(1);
        let mut worker = Self {
            child,
            send,
            recv,
            program: Program {
                draws: draws.to_vec(),
                shops: shops.to_vec(),
            },
            id: 0,
            verify,
        };
        std::thread::Builder::new()
            .name("spirelens-worker-io".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let mask = exchange(&mut input, &mut output, job);
                    let done = mask.is_err();
                    if tx.send(mask).is_err() || done {
                        break;
                    }
                }
            })
            .map_err(|_| "无法启动计算程序通信线程")?;
        // Probe both supported operations with many known pass and fail bits
        // before accepting a sparse real query (which might be all zeros).
        let probe = Program {
            draws: vec![Draw::new("act_selection", 0, 2, 1, false).unwrap()],
            shops: vec![ShopDraw {
                draw: 9,
                len: 23,
                slots: 6,
                rounded: shops.iter().any(|s| s.rounded),
                mask: 0x2ab4,
            }],
        };
        Self::dispatch(
            &worker.send,
            &worker.recv,
            &probe,
            0,
            SeedBlock::new(*b"0123456789AB"),
            4099,
            true,
        )?;
        worker.id = 1;
        Ok(worker)
    }
    fn dispatch(
        tx: &SyncSender<Job>,
        rx: &Receiver<Result<Bits, String>>,
        program: &Program,
        id: u32,
        block: SeedBlock,
        n: usize,
        verify: bool,
    ) -> Result<Bits, String> {
        let job = program.packet(id, block, n);
        tx.try_send(job).map_err(|_| "计算程序连接已关闭")?;
        let bits = rx
            .recv_timeout(Duration::from_secs(if id == 0 { 15 } else { 5 }))
            .map_err(|_| "计算程序超时或已退出")??;
        if verify {
            for i in 0..n {
                let actual = (bits[i / 32] >> (i % 32)) & 1 != 0;
                if actual != program.cpu(block.at(i).unwrap()) {
                    return Err(format!("第 {id} 批第 {} 位和 CPU 校验不一致", i + 1));
                }
            }
        }
        Ok(bits)
    }
    pub fn candidates(&mut self, block: SeedBlock, n: usize) -> Result<Bits, String> {
        assert!((1..=MAX_SEEDS).contains(&n) && n <= block.remaining());
        let bits = Self::dispatch(
            &self.send,
            &self.recv,
            &self.program,
            self.id,
            block,
            n,
            self.verify,
        )?;
        self.id += 1;
        Ok(bits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_wire_frames_never_receive_trust() {
        let mut job = [0; 32];
        job[1] = 1;
        job[4] = 7;
        let packets = [
            [REPLY, 1, 7, 0, 0x29],
            [REPLY, 0, 7, 0, 0],
            [0, 1, 7, 0, 0],
            [REPLY, 1, u32::MAX, 0, 0],
            [REPLY, 1, 7, 1, 0],
            [REPLY, 1, 7, 0, 128],
        ];
        for (i, p) in packets.iter().enumerate() {
            let mut input = vec![];
            let response: Vec<u8> = p.iter().flat_map(|x| x.to_le_bytes()).collect();
            let result = exchange(&mut input, &mut &response[..], job);
            if i == 0 {
                assert_eq!(result.unwrap(), vec![0x29]);
            } else {
                assert!(result.is_err());
            }
            assert_eq!(input.len(), 256);
            assert!(exchange(&mut Vec::new(), &mut &response[..18], job).is_err());
        }
    }
}
