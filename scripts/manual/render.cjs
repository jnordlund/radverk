const fs = require('node:fs'),
  sharp = require('sharp'),
  { chromium } = require('playwright');
(async () => {
  const browser = await chromium.launch({ channel: 'chrome', headless: true });
  try {
    const page = await browser.newPage();
    const dir = process.cwd() + '/docs/manual/assets/';
    let files = fs.readdirSync(dir).filter((f) => /\.(webp|png)$/.test(f));

    const limit = process.argv.slice(2);
    for (const stem of limit) {
      if (!/^[a-z0-9-]+$/.test(stem)) throw Error('Expected a frame name');
      if (!files.some((file) => file.split('.')[0] === stem)) files.push(stem + '.webp');
    }
    for (const file of files) {
      const n = file.split('.')[0];
      if (limit.length && !limit.includes(n)) continue;
      const lines = JSON.parse(fs.readFileSync('target/manual/frames/' + n + '.json'));
      // Use fixed demo identities and paths. Never publish host-specific values.
      for (const row of lines) {
        const text = row.map((cell) => cell[0]).join('');
        const mask = (match, value) => {
          if (!match || value.length > match[0].length) throw Error('Unexpected field in ' + n);
          for (const [i, c] of [...value.padEnd(match[0].length)].entries()) row[match.index + i][0] = c;
        };
        if (/PID [0-9]/.test(text)) {
          const id = text.includes('#1 Rex') ? '1' : '2';
          mask(text.match(/PID [0-9]+ · Pane block:fixture/), 'PID ' + id + ' · Pane block:demo-0' + id);
        }
        if (n.startsWith('project-') && text.includes('examples/')) {
          const path = text.match(/\/[^│]*?examples\/(Store)?/);
          mask(path, path[1] ? '/demo/examples/Store' : '/ demo/ examples/');
        }
        if (/\d\d:\d\d:\d\d/.test(text)) mask(text.match(/\d\d:\d\d:\d\d/), '09:41:00');
        const safe = row.map((cell) => cell[0]).join('');
        if (
          /\/ ?Users\/|\/home\/|\/private|\/var\/|block:fixture|hidden96/i.test(safe) ||
          safe.includes(process.cwd())
        )
          throw Error(n);
      }
      const data = await page.evaluate((lines) => {
        const c = document.createElement('canvas');
        c.width = 1248;
        c.height = 824;
        const ctx = c.getContext('2d', { alpha: false });
        const color = (s, bg) =>
          s === 'Reset' ? (bg ? '#10141d' : '#e5eaf4') : s === 'Black' ? '#05090e' : s.toLowerCase();
        ctx.fillStyle = '#10141d';
        ctx.fillRect(0, 0, c.width, c.height);
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        const edges = {
          '─': '1010',
          '━': '2020',
          '│': '0101',
          '┃': '0202',
          '┌': '0110',
          '┐': '1100',
          '└': '0011',
          '┘': '1001',
          '┍': '0120',
          '┑': '2100',
          '┕': '0021',
          '┙': '2001',
          '┼': '1111',
          '├': '0111',
          '┤': '1101',
          '┬': '1110',
          '┴': '1011',
        };
        for (let pass = 0; pass < 2; pass++)
          lines.forEach((row, i) =>
            row.forEach(([s, f, b, m], j) => {
              const x = 24 + j * 10,
                y = 12 + i * 20;
              if (!pass) {
                ctx.fillStyle = color(b, true);
                ctx.fillRect(x, y, 10, 20);
                return;
              }
              ctx.fillStyle = color(f, false);
              if (m.includes('UNDERLINED')) ctx.fillRect(x, y + 18, 10, 1);
              if (s === ' ') return;
              if (edges[s]) {
                const [l, d, r, u] = [...edges[s]].map(Number);
                if (l) ctx.fillRect(x, y + 10, 6, l);
                if (r) ctx.fillRect(x + 5, y + 10, 5, r);
                if (u) ctx.fillRect(x + 5, y, u, 11);
                if (d) ctx.fillRect(x + 5, y + 10, d, 10);
                return;
              }
              const wide = /[東 🦀京]/u.test(s);
              ctx.font =
                (m.includes('BOLD') ? 'bold ' : '') +
                (m.includes('ITALIC') ? 'italic ' : '') +
                '16px Menlo, monospace';
              ctx.fillText(s, x + (wide ? 10 : 5), y + 11, wide ? 20 : 10);
            }),
          );
        return c.toDataURL('image/png').split(',')[1];
      }, lines);
      const img = sharp(Buffer.from(data, 'base64'));
      if (file.endsWith('webp')) await img.webp({ lossless: true, effort: 4 }).toFile(dir + file);
      else await img.png({ compressionLevel: 9 }).toFile(dir + file);
      if (fs.existsSync(process.cwd() + '/website/demo/' + file))
        fs.copyFileSync(dir + file, process.cwd() + '/website/demo/' + file);
      console.log(file);
    }
  } finally {
    await browser.close();
  }
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
