/* One round can span several requests. Only a complete, validated NDJSON
 * record commits a cursor. The next request always starts at that cursor. */
const SpireSearch = (() => {
  'use strict';
  const alphabet = '0123456789ABCDEFGHJKLMNPQRSTUVWXYZ';
  const valid = seed => typeof seed === 'string' && /^[0-9A-HJ-NP-Z]{12}$/.test(seed);
  const abort = () => new DOMException('已停止', 'AbortError');
  const transient = message => Object.assign(new Error(message), { retry: true });
  const clock = () => performance.now();

  function advance(seed, count) {
    const digits = [...seed];
    for (let i = 11; i >= 0 && count; i--) {
      count += alphabet.indexOf(digits[i]);
      digits[i] = alphabet[count % 34];
      count = Math.floor(count / 34);
    }
    return digits.join('');
  }
  function retryAfter(value) {
    if (!value) return 0;
    const ms = /^\s*\d+\s*$/.test(value) ? Number(value) * 1000 : Date.parse(value) - Date.now();
    return Number.isFinite(ms) && ms > 0 ? ms : 0;
  }
  function pause(ms, signal) {
    return new Promise((resolve, reject) => {
      const cancel = () => { clearTimeout(id); reject(abort()); };
      const id = setTimeout(() => {
        signal.removeEventListener('abort', cancel);
        resolve();
      }, ms);
      if (signal.aborted) cancel();
      else signal.addEventListener('abort', cancel, {once:true});
    });
  }
  function create(query, service, auto) {
    const autoMs = auto && service?.auto_ms > 0 ? Math.min(600000, service.auto_ms) : 0;
    return {
      start:query.start, next:query.start, scanned:0, found:0, cached:0, budget:query.budget, limit:query.limit,
      autoMs, elapsed:0, slices:0, estimated:null, eta:null, reason:'', tier:'', waiting:'',
      idleMs:service ? Math.max(45000, (service.slice_wall_ms || 0) + 15000) : 0
    };
  }
  function tick(s, now = clock()) {
    if (s.began == null) return;
    s.elapsed = Math.max(0, Math.round(now - s.began));
    // Waiting for the network and other rooms counts towards the user's time.
    // Once a real match exists, prefer the observed rate over independence.
    const observed = s.found - s.cached;
    s.eta = s.scanned && s.elapsed && (observed || s.estimated)
      ? observed ? s.elapsed / observed : s.estimated * s.elapsed / s.scanned
      : null;
  }
  function commit(query, s, piece, p) {
    if (p.error) throw new Error(p.error);
    if (p.version !== query.party.version || !Array.isArray(p.results) ||
        p.results.some(r => r.version !== p.version)) throw new Error('搜索数据不符合所选版本，已停止。');
    const first = piece.start == null;
    // Reused seeds do not belong to the new scan interval. Only the
    // zero-scan opening frame of a random, non-fresh request may carry them.
    const reused = p.cached !== undefined;
    if (reused && (!first || query.start || query.fresh || s.cached || p.scanned !== 0 ||
        !Number.isSafeInteger(p.cached) || p.cached < 1 || p.cached !== p.results.length ||
        p.results.some(r=>!valid(r.seed)) || new Set(p.results.map(r=>r.seed)).size !== p.cached ||
        (p.done && p.found !== query.limit))) throw new Error('种子池进度无效，已停止。');
    if (piece.done || typeof p.done !== 'boolean' || !valid(p.start) ||
        (first ? query.start && p.start !== query.start : piece.start !== p.start) ||
        !Number.isSafeInteger(p.scanned) || p.scanned < piece.scanned || p.scanned > query.budget ||
        p.found !== piece.found + p.results.length || p.found > query.limit ||
        (!reused && p.results.length > p.scanned - piece.scanned) || p.next !== advance(p.start, p.scanned) ||
        (p.done && p.scanned < 1 && !reused) || (!p.done && p.found === query.limit)) {
      throw new Error('搜索进度或断点不一致，已停止。');
    }
    // Ranges are shorter than one wrap of the 12-character counter. Compare
    // in traversal order, including the Z...Z to 0...0 boundary.
    const from = s.next || p.start;
    const wraps = p.next < from;
    let lower = from;
    for (const r of reused ? [] : p.results) {
      if (!valid(r.seed) || (wraps && lower >= from ? r.seed < lower && r.seed >= p.next :
          r.seed < lower || r.seed >= p.next)) throw new Error('命中顺序与断点不一致，已停止。');
      lower = advance(r.seed, 1);
    }
    s.start ||= p.start;
    if (reused) s.cached = p.cached;
    s.next = p.next;
    s.scanned += p.scanned - piece.scanned;
    s.found += p.found - piece.found;
    if (Number.isSafeInteger(p.estimated_seeds) && p.estimated_seeds > 0) s.estimated = p.estimated_seeds;
    Object.assign(piece, {start:p.start, scanned:p.scanned, found:p.found, done:p.done, reason:p.stop_reason});
  }
  async function read(query, s, signal, request, frame) {
    const active = new AbortController();
    const cancel = () => active.abort();
    let timer, stalled = false, reader;
    const arm = () => {
      if (!s.idleMs) return;
      clearTimeout(timer);
      timer = setTimeout(() => { stalled = true; cancel(); }, s.idleMs);
    };
    signal.addEventListener('abort', cancel, {once:true});
    const piece = {scanned:0, found:0, done:false};
    try {
      if (signal.aborted) throw abort();
      arm();
      let response;
      try { response = await request(query, active.signal); }
      catch (e) { if (e instanceof TypeError) throw transient('连接未建立。'); throw e; }
      if (!response.body) throw transient('未收到搜索进度。');
      reader = response.body.getReader();
      const dec = new TextDecoder();
      let buf = '';
      for (;;) {
        let chunk;
        try { chunk = await reader.read(); }
        catch { throw transient('连接已中断。'); }
        if (signal.aborted) throw abort();
        if (chunk.done) break;
        buf += dec.decode(chunk.value, {stream:true});
        let end;
        while ((end = buf.indexOf('\n')) >= 0) {
          const row = buf.slice(0, end).trim();
          buf = buf.slice(end + 1);
          if (!row) continue;
          const p = JSON.parse(row);
          commit(query, s, piece, p);
          arm();
          frame(p.results);
        }
        if (piece.done) return piece.reason || 'budget';
      }
      // Never commit an unterminated tail, even if it happens to parse.
      throw transient('进度传输未完成。');
    } catch (e) {
      if (signal.aborted) throw abort();
      if (stalled) throw transient('长时间未收到进度。');
      throw e;
    } finally {
      clearTimeout(timer);
      signal.removeEventListener('abort', cancel);
      if (!piece.done) cancel();
      if (reader) reader.releaseLock();
    }
  }
  async function execute(query, s, {signal, request, update, wait = pause, now = clock, random = Math.random}) {
    s.began = now();
    const refresh = (rows = []) => { tick(s, now()); update(rows); };
    const expired = () => s.autoMs && now() - s.began >= s.autoMs;
    const finish = reason => {
      s.reason = reason;
      s.waiting = '';
      s.tier = s.scanned && s.found === s.cached && (reason === 'estimate' || reason === 'timeout') ? 'gpu_reserved' : 'cpu';
      refresh();
    };
    let retries = 0;
    for (;;) {
      if (signal.aborted) throw abort();
      if (expired()) return finish('timeout');
      const body = {...query, start:s.next, limit:s.limit - s.found};
      s.slices++;
      s.waiting = '';
      refresh();
      let reason;
      try {
        reason = await read(body, s, signal, request, refresh);
        retries = 0;
      } catch (e) {
        if (signal.aborted) throw abort();
        if (s.found >= s.limit) return finish('limit');
        if (!s.autoMs || retries >= 4 || !(e.retry || [429,502,503,504].includes(e.status))) throw e;
        const delay = Math.max(e.retryAfterMs || 0, 650 * 2**retries) + Math.floor(random() * 500);
        retries++;
        s.waiting = (e.status === 429 ? '请求过多' : '连接中断') + '，' + Math.ceil(delay/1000) + ' 秒后重试（' + retries + '/4）';
        refresh();
        await wait(Math.min(delay, Math.max(0, s.autoMs - s.elapsed)), signal);
        continue;
      }
      if (s.found >= s.limit) return finish('limit');
      if (!s.autoMs) return finish(reason);
      if (expired()) return finish('timeout');
      if (s.eta != null && s.eta > s.autoMs) return finish('estimate');
      // Jitter avoids bursts from several tabs behind the same proxy address.
      await wait(260 + Math.floor(random() * 280), signal);
    }
  }
  return {create, execute, tick, advance, retryAfter};
})();
if (typeof module !== 'undefined' && module.exports) module.exports = SpireSearch;
