// Draws the diagrams in this folder, each in a light and a dark version.
// Usage: node docs/images/build.mjs
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const OUT = path.dirname(fileURLToPath(import.meta.url));
const FONT = `-apple-system,BlinkMacSystemFont,'Segoe UI','Noto Sans',Helvetica,Arial,sans-serif`;
const MONO = `ui-monospace,SFMono-Regular,'SF Mono',Menlo,Consolas,'Liberation Mono',monospace`;

const THEMES = {
  dark: { page: '#0B0D15', line: '#262B3D', card: '#171A26', raised: '#1F2436', text: '#EDEFF7', dim: '#A3A9BD', wire: '#5C6480', violet: '#A78BFA', violetFill: '#2A2150', cyan: '#22D3EE', cyanFill: '#0E2F3A', green: '#34D399', greenFill: '#0F3329', orange: '#FB923C', dot: '#8A92AB' },
  light: { page: '#F7F8FC', line: '#DDE1EC', card: '#FFFFFF', raised: '#EEF0F8', text: '#10131C', dim: '#535A6E', wire: '#8C94AB', violet: '#6D3FE0', violetFill: '#EDE7FD', cyan: '#0E7490', cyanFill: '#DDF4FA', green: '#047857', greenFill: '#DDF5EA', orange: '#B83C0B', dot: '#8A92AB' },
};

const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;');

function kit(t) {
  const text = (x, y, s, o = {}) =>
    `<text x="${x}" y="${y}" fill="${o.fill ?? t.text}" font-size="${o.size ?? 16}" font-weight="${o.weight ?? 400}" text-anchor="${o.anchor ?? 'start'}" font-family="${o.mono ? MONO : FONT}"${o.halo ? ` stroke="${o.halo}" stroke-width="5" stroke-linejoin="round" paint-order="stroke"` : ''}>${esc(s)}</text>`;
  const box = (x, y, w, h, o = {}) =>
    `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${o.r ?? 12}" fill="${o.fill ?? t.card}" stroke="${o.stroke ?? t.line}" stroke-width="${o.sw ?? 1.5}"${o.dash ? ` stroke-dasharray="${o.dash}"` : ''}/>`;
  const wire = (d, o = {}) =>
    `<path d="${d}" fill="none" stroke="${o.stroke ?? t.wire}" stroke-width="${o.sw ?? 2}" stroke-linecap="round"${o.dash ? ` stroke-dasharray="${o.dash}"` : ''}${o.head === false ? '' : ` marker-end="url(#${o.headId ?? 'head'})"`}/>`;
  const dot = (x, y, r, fill, o = {}) =>
    `<circle cx="${x}" cy="${y}" r="${r}" fill="${fill}"${o.stroke ? ` stroke="${o.stroke}" stroke-width="${o.sw ?? 2}"` : ''}/>`;
  const step = (x, y, n, label) =>
    dot(x + 14, y, 14, t.violetFill) + text(x + 14, y + 5.5, n, { size: 15, weight: 700, fill: t.violet, anchor: 'middle' }) + text(x + 38, y + 6, label, { size: 18, weight: 650 });
  const tick = (x, y) =>
    dot(x, y, 12, t.greenFill) + `<path d="M${x - 5} ${y}l3.6 4 6.4-8" fill="none" stroke="${t.green}" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>`;
  return { t, text, box, wire, dot, step, tick };
}

const page = (t, w, h, title, desc, body) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" role="img" aria-labelledby="title desc">
<title id="title">${esc(title)}</title>
<desc id="desc">${esc(desc)}</desc>
<defs>${[['head', t.wire], ['headViolet', t.violet], ['headCyan', t.cyan]].map(([id, c]) => `<marker id="${id}" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0 0.8L9 5L0 9.2z" fill="${c}"/></marker>`).join('')}</defs>
<rect x="1" y="1" width="${w - 2}" height="${h - 2}" rx="18" fill="${t.page}" stroke="${t.line}" stroke-width="1.5"/>
${body}
</svg>
`;

function runFlow(k) {
  const { t, text, box, wire, step, tick } = k;
  let b = '';
  const rows = [118, 228, 338];
  b += step(36, 52, 1, 'You ask') + step(262, 52, 2, 'It plans') + step(496, 52, 3, 'Workers write') + step(792, 52, 4, 'Tests decide') + step(1030, 52, 5, 'It merges');
  // request
  b += box(36, 208, 178, 120, { fill: t.cyanFill, stroke: t.cyan });
  b += text(52, 238, 'Your request', { size: 14, weight: 650, fill: t.cyan }) + text(52, 266, 'Add coupons', { size: 17 }) + text(52, 290, 'to the checkout', { size: 17 }) + text(52, 314, 'and test them.', { size: 17 });
  b += wire('M214 268H256', { stroke: t.cyan, headId: 'headCyan' });
  // plan
  b += box(262, 118, 190, 300, { stroke: t.violet, fill: t.card });
  b += text(278, 148, 'Orchestrator', { size: 17, weight: 650, fill: t.violet }) + text(278, 170, 'one AI model that', { size: 14, fill: t.dim }) + text(278, 188, 'splits the job', { size: 14, fill: t.dim });
  ['Coupon rules', 'Price total', 'Checkout page'].forEach((s, i) => { b += box(278, 208 + i * 66, 158, 52, { fill: t.raised, r: 8 }) + text(290, 231 + i * 66, s, { size: 15, weight: 600 }) + text(290, 250 + i * 66, `task ${i + 1}`, { size: 13, fill: t.dim }); });
  const jobs = [['Worker A', 'Anthropic model', 'coupons.py'], ['Worker B', 'OpenAI model', 'pricing.py'], ['Worker C', 'model on your machine', 'checkout.py']];
  jobs.forEach(([n, m, f], i) => {
    const y = rows[i];
    b += wire(`M436 ${234 + i * 66}C468 ${234 + i * 66} 462 ${y + 44} 490 ${y + 44}`, { stroke: t.violet, headId: 'headViolet' });
    b += box(496, y, 248, 88) + text(514, y + 28, n, { size: 16, weight: 650 }) + text(514, y + 48, m, { size: 14, fill: t.dim }) + text(514, y + 72, `writes only ${f}`, { size: 13, mono: true });
    b += wire(`M744 ${y + 44}H786`);
    b += box(792, y + 12, 186, 64) + tick(818, y + 44) + text(840, y + 40, 'Your tests pass', { size: 15, weight: 600 }) + text(840, y + 59, i === 1 ? 'on the second try' : 'on the first try', { size: 13, fill: t.dim });
    b += wire(`M978 ${y + 44}C1006 ${y + 44} 1000 268 1024 268`);
  });
  b += box(1030, 200, 196, 136, { fill: t.greenFill, stroke: t.green }) + text(1046, 230, 'Run branch', { size: 16, weight: 650, fill: t.green }) + text(1046, 254, 'kgraf/<run>', { size: 15, mono: true }) + text(1046, 284, 'All tests run again', { size: 14, fill: t.dim }) + text(1046, 304, 'on the merged code.', { size: 14, fill: t.dim });
  b += wire('M1128 336V372', { stroke: t.cyan, headId: 'headCyan' }) + box(1030, 378, 196, 62, { fill: t.cyanFill, stroke: t.cyan }) + text(1046, 404, 'You land it', { size: 16, weight: 650, fill: t.cyan }) + text(1046, 425, 'on your branch', { size: 14, fill: t.dim });
  b += box(496, 452, 482, 44, { fill: 'none', dash: '5 5' }) + text(737, 479, 'Each worker has its own copy of the code and a sandbox.', { size: 14, fill: t.dim, anchor: 'middle' });
  b += text(262, 474, 'Failed tests send the', { size: 14, fill: t.dim }) + text(262, 492, 'task to a new attempt.', { size: 14, fill: t.dim });
  return page(t, 1262, 524, 'How a kGraf run works', 'You ask for a change. The orchestrator splits it into tasks. Workers on different AI models each write their own files. Your tests decide what passes. Passing work merges onto a run branch, and you land it on your branch.', b);
}

function codeGraph(k) {
  const { t, text, box, wire, dot, step } = k;
  let b = step(36, 50, 1, 'Your source files') + step(420, 50, 2, 'The code graph') + step(890, 50, 3, 'What a worker is given');
  const code = [['def total(cart):', 0], ['s = subtotal(cart)', 1], ['s -= discount(cart)', 1], ['return s + tax(s)', 1]];
  b += box(60, 84, 270, 60, { r: 10 }) + text(76, 110, 'coupons.py', { size: 14, mono: true, fill: t.dim });
  b += box(48, 122, 282, 66, { r: 10 }) + text(64, 150, 'cart.py', { size: 14, mono: true, fill: t.dim });
  b += box(36, 178, 300, 192, { r: 10 }) + text(52, 206, 'pricing.py', { size: 14, mono: true, fill: t.dim }) + `<path d="M36 222H336" stroke="${t.line}" stroke-width="1.5"/>`;
  code.forEach(([s, ind], i) => { b += text(52 + ind * 24, 252 + i * 28, s, { size: 15, mono: true }); });
  b += wire('M348 262H408') + text(378, 246, 'index', { size: 14, fill: t.dim, anchor: 'middle' });
  const N = { total: [596, 226, 15], subtotal: [500, 158, 11], discount: [696, 158, 12], tax: [552, 330, 10], 'Cart': [470, 252, 12], 'find_coupon': [770, 248, 10], 'Coupon': [794, 134, 11], checkout: [676, 326, 13], refund: [610, 402, 9], email: [774, 392, 9], invoice: [470, 396, 9] };
  const hot = new Set(['total', 'subtotal', 'discount', 'tax']);
  const E = [['total', 'subtotal'], ['total', 'discount'], ['total', 'tax'], ['subtotal', 'Cart'], ['discount', 'find_coupon'], ['find_coupon', 'Coupon'], ['discount', 'Coupon'], ['checkout', 'total'], ['checkout', 'email'], ['refund', 'checkout'], ['invoice', 'tax'], ['checkout', 'find_coupon']];
  for (const [a, c] of E) { const h = hot.has(a) && hot.has(c); b += wire(`M${N[a][0]} ${N[a][1]}L${N[c][0]} ${N[c][1]}`, { stroke: h ? t.violet : t.wire, sw: h ? 3 : 1.5, head: false }); }
  for (const [n, [x, y, r]] of Object.entries(N)) { const h = hot.has(n); if (h) b += dot(x, y, r + 8, t.violetFill); b += dot(x, y, r, h ? t.violet : t.dot); }
  for (const [n, [x, y, r]] of Object.entries(N)) { const h = hot.has(n); b += text(x, y + r + 21, n, { size: 14, mono: true, anchor: 'middle', halo: t.page, fill: h ? t.text : t.dim, weight: h ? 650 : 400 }); }
  b += wire('M826 262H880', { stroke: t.violet, headId: 'headViolet' }) + text(853, 246, 'slice', { size: 14, fill: t.violet, anchor: 'middle' });
  b += box(890, 92, 312, 278, { stroke: t.violet });
  b += text(908, 122, 'A slice around "total"', { size: 16, weight: 650, fill: t.violet });
  [['pricing.py', 'total'], ['pricing.py', 'subtotal'], ['pricing.py', 'discount'], ['pricing.py', 'tax']].forEach(([f, n], i) => { b += box(908, 140 + i * 42, 276, 34, { r: 8, fill: t.raised }) + dot(926, 157 + i * 42, 6, t.violet) + text(942, 162 + i * 42, n, { size: 14, mono: true, weight: 600 }) + text(1172, 162 + i * 42, f, { size: 13, mono: true, fill: t.dim, anchor: 'end' }); });
  b += text(908, 334, 'Only the code that matters for the task,', { size: 14, fill: t.dim }) + text(908, 354, 'cut to a size limit you can set.', { size: 14, fill: t.dim });
  b += text(36, 412, 'Files are parsed on your machine.', { size: 14, fill: t.dim }) + text(36, 432, 'No model is called.', { size: 14, fill: t.dim });
  b += text(890, 412, 'The desktop app draws this same graph', { size: 14, fill: t.dim }) + text(890, 432, 'as a galaxy you can explore.', { size: 14, fill: t.dim });
  return page(t, 1238, 460, 'From source files to a worker’s context', 'kGraf parses source files into a graph of functions, types and calls. For each task it takes the part of the graph around the code in question, called a slice, and gives that to the worker.', b);
}

function branches(k) {
  const { t, text, box, wire, dot } = k;
  const L = { you: 92, run: 204, a: 300, b: 366, c: 432 };
  const lane = (y, x1, x2, c, o = {}) => wire(`M${x1} ${y}H${x2}`, { stroke: c, sw: o.sw ?? 4, head: false, dash: o.dash });
  let b = '';
  const label = (y, a, s, c) => text(36, y - 2, a, { size: 16, weight: 650, fill: c }) + text(36, y + 18, s, { size: 13, fill: t.dim });
  b += label(L.you, 'Your branch', 'for example main', t.cyan) + label(L.run, 'Run branch', 'kgraf/<run>', t.green);
  [['a', 'Worker A'], ['b', 'Worker B'], ['c', 'Worker C']].forEach(([l, n]) => { b += label(L[l], n, 'its own worktree', t.text); });
  b += lane(L.you, 230, 1160, t.cyan) + wire(`M300 ${L.you}C340 ${L.you} 330 ${L.run} 372 ${L.run}`, { stroke: t.green, sw: 4, head: false }) + lane(L.run, 372, 1040, t.green);
  const work = [['a', 400, 620, true], ['b', 420, 760, true], ['c', 440, 880, true]];
  work.forEach(([l, x, e]) => { b += wire(`M${x} ${L.run}C${x + 26} ${L.run} ${x + 10} ${L[l]} ${x + 46} ${L[l]}`, { stroke: t.wire, sw: 3, head: false }) + lane(L[l], x + 46, e - 60, t.wire, { sw: 3 }) + wire(`M${e - 60} ${L[l]}C${e - 24} ${L[l]} ${e - 34} ${L.run} ${e} ${L.run}`, { stroke: t.wire, sw: 3, head: false }); b += dot(x + 80, L[l], 7, t.dot) + dot(e - 90, L[l], 7, t.dot); });
  b += dot(566, L.b, 9, t.page, { stroke: t.orange, sw: 3 }) + text(566, L.b - 16, 'tests fail, retry', { size: 13, fill: t.orange, anchor: 'middle' });
  [620, 760, 880].forEach((x) => { b += dot(x, L.run, 10, t.green, { stroke: t.page, sw: 3 }); });
  b += text(620, L.run - 20, 'merge A', { size: 13, fill: t.dim, anchor: 'middle' }) + text(760, L.run - 20, 'merge B', { size: 13, fill: t.dim, anchor: 'middle' }) + text(880, L.run - 20, 'merge C', { size: 13, fill: t.dim, anchor: 'middle' });
  b += dot(980, L.run, 13, t.greenFill, { stroke: t.green }) + `<path d="M975 ${L.run}l3.6 4 6.4-8" fill="none" stroke="${t.green}" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>` + text(980, L.run + 34, 'whole test suite', { size: 13, fill: t.dim, anchor: 'middle' });
  b += wire(`M1040 ${L.run}C1080 ${L.run} 1056 ${L.you} 1096 ${L.you}`, { stroke: t.cyan, sw: 4, head: false }) + dot(1096, L.you, 12, t.cyan, { stroke: t.page, sw: 3 }) + text(1096, L.you - 24, 'you land the run', { size: 14, weight: 650, fill: t.cyan, anchor: 'middle' });
  b += dot(300, L.you, 9, t.cyan, { stroke: t.page, sw: 3 }) + text(300, L.you - 22, 'run starts', { size: 13, fill: t.dim, anchor: 'middle' });
  b += text(690, L.you - 18, 'does not move while agents work', { size: 14, fill: t.dim, anchor: 'middle' });
  b += box(930, 286, 262, 162, { r: 12 }) + dot(952, 314, 7, t.dot) + text(970, 319, 'work in a worktree', { size: 14 }) + dot(952, 344, 8, t.green) + text(970, 349, 'passing work, merged', { size: 14 }) + dot(952, 374, 6, t.page, { stroke: t.orange, sw: 3 }) + text(970, 379, 'a failed attempt, not merged', { size: 14 }) + dot(952, 404, 8, t.cyan) + text(970, 409, 'one merge commit, yours', { size: 14 }) + text(946, 434, 'A worktree is a separate checkout.', { size: 13, fill: t.dim });
  return page(t, 1220, 474, 'Where the work lives in git', 'Your branch does not move while agents work. Each worker commits in its own worktree. Work that passes its tests merges onto a run branch. When you land the run, your branch gets one merge commit.', b);
}

function architecture(k) {
  const { t, text, box, wire } = k;
  let b = box(36, 36, 850, 512, { fill: 'none', dash: '6 6', r: 16 }) + text(56, 66, 'Your machine: one kGraf process', { size: 15, weight: 650, fill: t.dim });
  const part = (x, y, w, h, title, lines, o = {}) => box(x, y, w, h, o) + text(x + 16, y + 28, title, { size: 16, weight: 650, fill: o.ink ?? t.text }) + lines.map((s, i) => text(x + 16, y + 51 + i * 19, s, { size: 14, fill: t.dim })).join('');
  b += part(56, 84, 390, 82, 'Desktop app  (kgraf-app)', ['draws the graph, takes your requests'], { stroke: t.cyan, fill: t.cyanFill, ink: t.cyan });
  b += part(476, 84, 390, 82, 'Command line  (kgraf)', ['the same engine, for a terminal or a script'], { stroke: t.cyan, fill: t.cyanFill, ink: t.cyan });
  b += wire('M251 166V204', { stroke: t.cyan, headId: 'headCyan' }) + wire('M671 166V186H330V204', { stroke: t.cyan, headId: 'headCyan' });
  b += part(56, 210, 390, 100, 'Orchestrator', ['plans, assigns tasks, answers questions,', 'merges the work that passes'], { stroke: t.violet, fill: t.violetFill, ink: t.violet });
  b += part(476, 210, 390, 100, 'Code graph', ['functions, types, calls, who is editing what;', 'gives each worker a slice'], {});
  b += wire('M446 260H470', { stroke: t.violet, headId: 'headViolet' });
  b += wire('M251 310V344', { stroke: t.violet, headId: 'headViolet' }) + wire('M520 310V344');
  b += part(56, 350, 520, 92, 'Workers', ['one per task, each in its own git worktree and sandbox;', 'they read slices, edit files and run your tests'], { stroke: t.violet });
  b += part(606, 350, 260, 92, 'Model calls', ['for orchestrator and workers;', 'each one goes in the ledger'], {});
  b += wire('M576 396H600', { stroke: t.violet, headId: 'headViolet' });
  b += box(56, 462, 810, 68, { fill: t.raised }) + text(72, 491, 'Files in your project, in .kgraf/', { size: 15, weight: 650 }) + text(72, 513, 'graph database  ·  token ledger  ·  schedules  ·  transcripts of every run', { size: 14, fill: t.dim });
  b += text(912, 66, 'Outside, only what you set up', { size: 15, weight: 650, fill: t.dim });
  b += part(956, 84, 246, 92, 'MCP servers', ['extra tools for agents,', 'on your machine or hosted'], {});
  b += part(956, 210, 246, 100, 'Package registries', ['project dependencies,', 'only if you allow it'], {});
  b += part(956, 350, 246, 92, 'AI models', ['cloud providers with your', 'keys, or a local server'], { stroke: t.violet });
  b += wire('M866 396H950', { stroke: t.violet, headId: 'headViolet' });
  b += wire('M886 130H950', {}) + wire('M886 260H950', {});
  return page(t, 1238, 584, 'What is inside kGraf', 'One process on your machine holds the desktop app or command line, the orchestrator, the code graph, the workers and one place that makes every model call and writes the ledger. Outside it are only the AI models, MCP servers and package registries that you set up.', b);
}

const DIAGRAMS = { 'run-flow': runFlow, 'code-graph': codeGraph, branches, architecture };
for (const [theme, colors] of Object.entries(THEMES)) {
  for (const [name, draw] of Object.entries(DIAGRAMS)) {
    fs.writeFileSync(path.join(OUT, `${name}-${theme}.svg`), draw(kit(colors)));
  }
}
