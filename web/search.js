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
  function create(query, service, auto, {autoMsLeft = 600000} = {}) {
    const autoMs = auto && service?.auto_ms > 0 ? Math.max(0, Math.min(600000, autoMsLeft, service.auto_ms)) : 0;
    return {
      start:query.start, next:query.start, scanned:0, found:0, cached:0, budget:query.budget, limit:query.limit,
      autoMs, elapsed:0, slices:0, estimated:null, eta:null, reason:'', tier:'', waiting:'', retryAt:0,
      idleMs:service ? Math.max(45000, (service.slice_wall_ms || 0) + 15000) : 0
    };
  }
  // Only serialise confirmed frames and active time. A reader, pending bytes
  // and the page-specific performance clock must never outlive a document.
  function snapshot({start,next,scanned,found,cached,elapsed,slices,estimated,autoMs,retryAt,bottlenecks}) {
    return {start,next,scanned,found,cached,elapsed,slices,estimated,autoMs,retryAt,...(bottlenecks?{bottlenecks}:{})};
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
  const validHints=items=>Array.isArray(items) && items.length<=3 && items.every(x=>x && typeof x.path==='string' &&
    /^1(?:\.[1-9]\d?){0,10}$/.test(x.path) && Number.isSafeInteger(x.without) && x.without>=1);
  function assessment(row,spec,bonuses) {
    const scene=Number.isSafeInteger(row.scenario) && spec?.scenarios?.[row.scenario-1];
    if (!scene || !Array.isArray(row.players) || row.players.length!==scene.picks.length ||
        row.players.some((p,i)=>!p || p.pick!==scene.picks[i] || p.hero!==spec.party.players[i])) return null;
    const index=path=>bonuses.findIndex(b=>b.path===path);
    const map=paths=>Array.isArray(paths) && paths.length<=bonuses.length ? paths.map(index):null;
    const hits=row.bonus?.hits??map(row.explain?.bonusHits);
    const unknown=row.bonus?.unknown??map(row.explain?.unknown);
    if(!Array.isArray(hits)||!Array.isArray(unknown)||hits.length+unknown.length>bonuses.length) return null;
    const ids=[...hits,...unknown];
    if(new Set(ids).size!==ids.length || ids.some(i=>!Number.isSafeInteger(i)||i<0||i>=bonuses.length) ||
       row.score!==hits.reduce((s,i)=>s+bonuses[i].weight,0)) return null;
    return {hits,unknown};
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
    const byScore=(a,b)=>b.score-a.score || (a.seed<b.seed?-1:a.seed>b.seed?1:0);
    const traversal=(a,b)=>Number(a<from)-Number(b<from) || (a<b?-1:a>b?1:0);
    const ranked=query.spec && query.bonuses.length>0;
    const seen=new Set();
    for(const [i,r] of p.results.entries()) {
      if(query.spec && !assessment(r,query.spec,query.bonuses))
        throw new Error('领取方案或加分明细与查询不一致，已停止。');
      if(!valid(r.seed) || seen.has(r.seed) || !reused &&
        !(wraps?r.seed>=from||r.seed<p.next:r.seed>=from&&r.seed<p.next) ||
        i && (ranked?byScore(p.results[i-1],r)>0:!reused && traversal(p.results[i-1].seed,r.seed)>=0))
        throw new Error('命中顺序与断点不一致，已停止。');
      seen.add(r.seed);
    }
    if(ranked) {
      piece.ranks??=[];
      piece.ranks.push(...p.results.map(({score,seed})=>({score,seed})));
      if(p.done && (!Array.isArray(p.ranking)||p.ranking.length!==piece.ranks.length||
          piece.ranks.sort(byScore).some((item,i)=>item.seed!==p.ranking[i])))
        throw new Error('分片排名与已收结果不一致，已停止。');
    }
    s.start ||= p.start;
    if (reused) s.cached = p.cached;
    s.next = p.next;
    s.scanned += p.scanned - piece.scanned;
    s.found += p.found - piece.found;
    if (p.bottlenecks?.length && validHints(p.bottlenecks)) s.bottlenecks=p.bottlenecks;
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
    s.began = now() - s.elapsed;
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
      if (s.found >= s.limit) return finish('limit');
      if (!s.autoMs && s.scanned >= s.budget) return finish('budget');
      if (expired()) return finish('timeout');
      // Refreshing during a rate-limit wait should not defeat Retry-After.
      if (s.retryAt > Date.now()) {
        const ms = s.retryAt - Date.now();
        s.waiting = '等待重试，约 ' + Math.ceil(ms / 1000) + ' 秒';
        refresh();
        await wait(Math.min(ms, s.autoMs ? s.autoMs - s.elapsed : 600000), signal);
        if (expired()) return finish('timeout');
      }
      s.retryAt = 0;
      const body = {...query, start:s.next, limit:s.limit - s.found, budget:s.autoMs ? s.budget : s.budget - s.scanned};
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
        s.retryAt = Date.now() + delay;
        s.waiting = (e.status === 429 ? '请求过多' : '连接中断') + '，' + Math.ceil(delay/1000) + ' 秒后重试（' + retries + '/4）';
        refresh();
        await wait(Math.min(delay, Math.max(0, s.autoMs - s.elapsed)), signal);
        s.retryAt = 0;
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
  return {create, execute, tick, advance, retryAfter, snapshot, valid, assessment, validHints};
})();
if (typeof module !== 'undefined' && module.exports) module.exports = SpireSearch;


/* Browser-only checkpoints. One record contains the cursor and its hits.
 * Never store an inspect response, an HTTP header or an unfinished line. */
const SpireTasks = (() => {
  'use strict';
  const currentKey = 'spirelens.task.v1', listKey = 'spirelens.tasks.v1';
  const tabKey = 'spirelens.tab.v1', prefix = 'spirelens.lease.v1.';
  const cap = 1024 * 1024, ttl = 12000;
  const uuid = () => globalThis.crypto.randomUUID?.() ?? 'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g, c => {
    const n = crypto.getRandomValues(new Uint8Array(1))[0] & 15;
    return (c === 'x' ? n : n & 3 | 8).toString(16);
  });
  const uuidOK = v => typeof v === 'string' && /^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/.test(v);
  const count = (v,max=Number.MAX_SAFE_INTEGER,min=0) => Number.isSafeInteger(v) && v>=min && v<=max;
  const id = s => typeof s==='string' && /^[\w.]{1,100}$/.test(s);
  const appId = s => typeof s==='string' && /^[\w.+-]{1,100}$/.test(s);
  const vec = (v,max,fn,min=0) => Array.isArray(v) && v.length>=min && v.length<=max && v.every(fn);
  const canonical = v => JSON.stringify(v,(_,x)=>x && typeof x==='object' && !Array.isArray(x)
    ? Object.fromEntries(Object.keys(x).sort().map(k=>[k,x[k]])) : x);
  function key({party,filter,limit,budget,compact,fresh},spec) {
    return canonical({party,filter,limit,budget,compact:!!compact,fresh:!!fresh,spec});
  }
  function validSpec(t) {
    if (t.spec===undefined) return {bonuses:[]};
    try {
      const api=typeof module!=='undefined' && module.exports?require('./spec.js'):SpireSpec;
      const parsed=api.compile(t.spec,t.version);
      return canonical(parsed.party)===canonical(t.query.party) &&
        canonical(parsed.filter)===canonical(t.query.filter) && parsed;
    } catch {return false;}
  }
  function treeOK(tree) {
    let remaining = 100;
    function visit(n,depth) {
      if (depth>10 || --remaining<0 || !n || !id(n.kind)) return false;
      if (['all','any','not','players'].includes(n.kind))
        return count(n.min,4,1) && vec(n.children,n.kind==='not'?1:100,c=>visit(c,depth+1),1);
      return !('children' in n) && id(n.value) && count(n.act,3,1) && count(n.who,4,-1) &&
        count(n.from,10000,1) && count(n.to,10000,n.from) && ['Common','Uncommon','Rare','Shop'].includes(n.tier) &&
        (n.max_price===undefined || count(n.max_price,65535)) &&
        (n.on_sale===undefined || typeof n.on_sale==='boolean');
    }
    return visit(tree,0);
  }
  function preview(row,run) {
    if (row.seedOnly) return {seed:row.seed};
    const {seed,version,groups=[]} = row;
    const players = row.players.map(({hero,offer,pick,capsule})=>({hero,offer,pick,capsule:capsule||[]}));
    const acts = row.acts.map(({map,bosses,ancient})=>({map,bosses,ancient}));
    const bonus=row.scenario==null?null:SpireSearch.assessment(row,run.spec,run.bonuses||[]);
    return {seed,version,compact:true,players,acts,groups,...(bonus?{bonus,score:row.score,scenario:row.scenario}:{})};
  }
  function rowOK(row,party,spec,plan,app) {
    const n = party.players.length;
    if (!row || !SpireSearch.valid(row.seed)) return false;
    if (!row.compact) return Object.keys(row).length===1;
    const ranked=row.scenario!==undefined || row.bonus!==undefined || row.score!==undefined;
    // Earlier summaries carried no score. They can be viewed, but changing
    // the application version already prevents resuming that checkpoint.
    if(ranked && !SpireSearch.assessment(row,spec,plan.bonuses) ||
        !ranked && plan.advanced && !(app==='1.3.0' && spec?.scenarios?.length===1)) return false;
    const picks=ranked?spec.scenarios[row.scenario-1].picks:party.picks;
    return row.compact===true && row.version===party.version &&
      vec(row.players,n,(p,i)=>p && p.hero===party.players[i] && p.pick===picks[i] &&
        vec(p.offer,3,id,3) && vec(p.capsule,4,id),n) &&
      vec(row.acts,3,a=>a && id(a.map) && (!a.ancient || id(a.ancient)) && vec(a.bosses,2,id,1),3) &&
      vec(row.groups,100,g=>vec(g,n,i=>count(i,n-1)));
  }
  function valid(t) {
    const plan=t && validSpec(t);
    if (!t || t.schema!==1 || !uuidOK(t.taskId) || !id(t.version) || !appId(t.app) ||
        !count(t.updatedAt) || !count(t.createdAt,t.updatedAt) || !count(t.rev) ||
        !['running','interrupted','done','stopped','error'].includes(t.status) ||
        typeof t.stopReason!=='string' || typeof t.trimmed!=='boolean') return false;
    const q=t.query, p=q?.party, c=t.cursor, s=t.round;
    if (!c || !s || !p || p.version!==t.version || !vec(p.players,4,id,1) || !count(p.ascension,10) ||
        !vec(p.picks,p.players.length,x=>x===''||id(x),p.players.length) || !treeOK(q.filter) ||
        !count(q.limit,200,1) || !count(q.budget,100000000,1) || !count(q.workers,1024) ||
        typeof q.fresh!=='boolean' || typeof q.compact!=='boolean' || !plan || t.queryKey!==key(q,t.spec) ||
        !count(t.rounds,1000000,1) || !count(t.elapsed) || !SpireSearch.valid(c.origin) ||
        !SpireSearch.valid(c.next) || !count(c.scanned) || !count(c.found,200*t.rounds) ||
        !count(c.cached,Math.min(200,c.found)) || c.found-c.cached>c.scanned ||
        SpireSearch.advance(c.origin,c.scanned)!==c.next || !SpireSearch.valid(s.start) ||
        s.next!==c.next || !count(s.elapsed,t.elapsed) || !count(s.autoMs,600000) ||
        !count(s.slices,10000000) || !count(s.retryAt) || !count(s.found,Math.min(q.limit,c.found)) ||
        !count(s.cached,Math.min(c.cached,s.found)) || s.found-s.cached>s.scanned ||
        c.found-s.found<c.cached-s.cached || (t.rounds===1 &&
          (s.found!==c.found || s.cached!==c.cached || s.scanned!==c.scanned || s.elapsed!==t.elapsed)) ||
        !count(s.scanned,Math.min(c.scanned,q.budget*Math.max(1,s.slices))) ||
        (!s.autoMs && s.scanned>q.budget) || (s.estimated!=null && !count(s.estimated)) ||
        (s.bottlenecks!=null&&!SpireSearch.validHints(s.bottlenecks)) ||
        SpireSearch.advance(s.start,s.scanned)!==c.next ||
        !vec(t.results,Math.min(c.found,200),row=>rowOK(row,p,t.spec,plan,t.app)) ||
        new Set(t.results.map(r=>r.seed)).size!==t.results.length) return false;
    return t.trimmed || t.results.length===c.found;
  }
  function capture(run,app,build,now=Date.now()) {
    const {party,filter,limit,budget,workers,compact,fresh} = run.query;
    const query={party,filter,limit,budget,workers,compact:!!compact,fresh:!!fresh};
    const cursor={origin:run.origin,next:run.next,scanned:run.scanned,found:run.found,cached:run.cached};
    const results=run.results.slice(-200).map(row=>preview(row,run));
    return {schema:1,taskId:run.taskId,rev:++run.rev,app,build,version:run.version,query,queryKey:key(query,run.spec),
      ...(run.spec?{spec:run.spec}:{}),
      cursor,round:SpireSearch.snapshot(run.session),rounds:run.rounds,elapsed:run.ms,
      status:run.status,stopReason:run.stopReason||run.session.reason||'',createdAt:run.createdAt,
      updatedAt:Math.max(now,run.createdAt),results,trimmed:results.length!==run.found || results.some(r=>!r.compact)};
  }
  function hydrate(t,service) {
    const {origin,next,scanned,found,cached}=t.cursor, {party,filter}=t.query;
    const session=SpireSearch.create(t.query,service,t.round.autoMs>0,{autoMsLeft:t.round.autoMs});
    const autoMs=session.autoMs;
    Object.assign(session,t.round,{autoMs});
    const {version,taskId,rev,createdAt,rounds,elapsed:ms,stopReason,trimmed}=t;
    const base={scanned:scanned-session.scanned,found:found-session.found,cached:cached-session.cached,ms:ms-session.elapsed};
    const status=t.status==='running'?'interrupted':t.status;
    const results=t.results.map(r=>r.compact?r:{seed:r.seed,version,compact:true,seedOnly:true});
    if (stopReason==='estimate' || stopReason==='timeout') {
      session.tier=found===cached?'gpu_reserved':'cpu';
      session.eta=session.scanned && session.estimated ? session.estimated*session.elapsed/session.scanned : null;
    }
    return {taskId,rev,createdAt,version,origin,next,scanned,found,cached,rounds,ms,session,base,
      stopReason,status,trimmed,results,restored:true,query:t.query,tree:filter,party,spec:t.spec,message:'',start:session.start};
  }
  function trim(t,level) {
    return !level ? t : {...t,trimmed:true,results:level===1?t.results.map(({seed})=>({seed})):[]};
  }
  function newer(a,b) {
    return b && (!a || b.rev>a.rev || (b.rev===a.rev && b.results.length>a.results.length)) ? b : a;
  }
  function store({local,session,locks,notify=()=>{},clock=Date.now,doc=uuid()}) {
    let invalid=false, held=null;
    const drop=(box,k)=>{try{box?.removeItem(k);}catch{}};
    function read(box,k,max,check) {
      try {
        const raw=box?.getItem(k);
        if (!raw) return null;
        if (raw.length<=(max/2)) {
          const parsed=JSON.parse(raw);
          if (check(parsed)) return parsed;
        }
      } catch {}
      drop(box,k);
      if (k===currentKey || k===listKey) invalid=true;
      return null;
    }
    function write(box,k,value,max) {
      if (!box) return false;
      try {
        const raw=JSON.stringify(value);
        if (raw.length>max/2) return false; // UTF-16 storage bound
        box.setItem(k,raw);
        return true;
      } catch { return false; }
    }
    const list=()=>read(local,listKey,cap/2,v=>v?.schema===1 && vec(v.items,3,valid))?.items || [];
    const latest=(id)=>list().find(x=>x.taskId===id);
    function current() {
      const t=read(session,currentKey,cap,valid);
      return t && newer(t,latest(t.taskId));
    }
    function save(t) {
      if (!valid(t)) return {session:-1,recent:-1};
      const rest=list().filter(x=>x.taskId!==t.taskId).slice(0,2);
      let a=-1, b=-1;
      for (let level=0; level<=2 && (a<0 || b<0); ++level) {
        const item=trim(t,level);
        if (a<0 && write(session,currentKey,item,cap)) a=level;
        if (b<0 && write(local,listKey,{schema:1,items:[item,...rest.map(v=>trim(v,Math.max(1,level)))]},cap/2)) b=level;
      }
      if (a<0) drop(session,currentKey);
      return {session:a,recent:b};
    }
    function remove(id) {
      if (read(session,currentKey,cap,valid)?.taskId===id) drop(session,currentKey);
      const items=list().filter(x=>x.taskId!==id);
      if (!items.length) drop(local,listKey);
      else write(local,listKey,{schema:1,items},cap/2);
      notify(id);
    }
    const lease=id=>read(local,prefix+id,1024,v=>v && uuidOK(v.doc) && count(v.at));
    const busy=id=>{const l=lease(id);return !!(l && l.doc!==doc && Math.abs(clock()-l.at)<ttl);};
    function release() {
      if (!held) return;
      const {id,beat,unlock}=held;
      held=null; clearInterval(beat);
      if (lease(id)?.doc===doc) drop(local,prefix+id);
      unlock?.();
      notify(id);
    }
    async function acquire(id,onLost,automatic=false) {
      if (held || !uuidOK(id)) return false;
      let unlock;
      if (locks) {
        // A Web Lock stays exclusive even if a background tab misses heartbeats.
        const yes=await new Promise(resolve=>{
          locks.request('spirelens:'+id,{ifAvailable:true},lock=>{
            if (!lock) { resolve(false); return; }
            return new Promise(done=>{ unlock=done; resolve(true); });
          }).catch(()=>resolve(null));
        });
        if (yes===false) return false;
        if (yes===null) locks=null;
      }
      if (!locks && busy(id)) return false;
      const beat=()=>write(local,prefix+id,{doc,at:clock()},1024);
      const wrote=beat();
      if (!locks) {
        if (!wrote && automatic) return false;
        if (wrote) {
          await new Promise(resolve=>setTimeout(resolve,55));
          if (lease(id)?.doc!==doc) return false;
        }
      }
      held={id,unlock,beat:setInterval(()=>{
        if (!locks && busy(id)) { release(); onLost(); } else beat();
      },4000)};
      notify(id);
      return true;
    }
    function available(t,mode,visible) {
      const last=read(session,tabKey,1024,x=>count(x?.lastAutoResume))?.lastAutoResume || 0;
      const age=clock()-t.updatedAt;
      return !!session && ['reload','navigate'].includes(mode) && visible && age>=0 && age<=60000 &&
        (t.status==='running'||(t.status==='interrupted' && t.stopReason==='unload')) &&
        t.round.autoMs-t.round.elapsed>=5000 && t.round.found<t.query.limit &&
        clock()-last>=20000 && !busy(t.taskId);
    }
    return {current,latest,list,save,remove,release,acquire,busy,available,
      markAuto:()=>write(session,tabKey,{lastAutoResume:clock()},1024),
      clear:()=>drop(session,currentKey),damaged:()=>invalid};
  }
  return {store,valid,treeOK,key,canonical,uuid,capture,hydrate,newer,currentKey,listKey,tabKey,prefix};
})();
if (typeof module!=='undefined' && module.exports) module.exports.tasks=SpireTasks;
