// Optional developer check. The native CLI receives only a seed + party on
// stdin, via a direct child process. No browser, network or temporary files.
'use strict';
const fs = require('node:fs');
const { spawnSync } = require('node:child_process');
const { parse, compare } = require('../web/history.js');

async function main() {
  const [program, file, progress] = process.argv.slice(2);
  if (!program || !file) throw new Error('Usage: node scripts/check-history.cjs <spirelens> <history.run|-> [3,1]');
  if (file !== '-' && fs.statSync(file).size > 8388608) throw new Error('记录文件太大。');
  const run = parse(fs.readFileSync(file === '-' ? 0 : file, 'utf8'));
  if (progress !== undefined) {
    if (!/^[0-3](,[0-3]){0,3}$/.test(progress) || progress.split(',').length !== run.party.players.length)
      throw new Error('每个席位需要一个解锁组数，范围为 0–3。');
    run.party.card_unlocks = progress.split(',').map(Number);
  }
  const report = await compare(run, input => {
    const proc = spawnSync(program, ['inspect', '-'], {
      input: JSON.stringify(input), encoding: 'utf8', windowsHide: true, timeout: 10000
    });
    if (proc.error) throw new Error('无法运行指定的塔镜程序。');
    if (proc.status !== 0) throw new Error('请检查游戏版本、角色与解锁参数。');
    return JSON.parse(proc.stdout);
  });
  const mismatches = report.rows.filter(r => !r.ok);
  const output = {
    version: run.party.version,
    seats: run.party.players.length,
    card_unlocks: run.party.card_unlocks || 'all',
    checked: report.rows.length,
    matched: report.rows.length - mismatches.length,
    mismatches, skipped: report.skipped
  };
  console.log(JSON.stringify(output, null, 2));
  if (!output.checked || mismatches.length) process.exitCode = 1;
}
main().catch(err => {
  console.error(err.code ? '无法读取指定的历史记录。' : err.message);
  process.exitCode = 2;
});
