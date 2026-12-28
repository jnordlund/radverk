const { chromium } = require('playwright'),
  fs = require('fs'),
  path = require('path'),
  assert = require('assert/strict');
const root = process.cwd(),
  site = 'https://radverk.dev';
(async () => {
  const browser = await chromium.launch({ channel: 'chrome', headless: true });
  try {
    const ctx = await browser.newContext({ reducedMotion: 'reduce' }),
      issues = [];
    await ctx.route('**/*', async (r) => {
      const u = new URL(r.request().url());
      if (u.origin !== site) return r.abort();
      const file = path.join(
        root,
        u.pathname.startsWith('/docs/') ? 'target/site' : 'website',
        u.pathname,
        u.pathname.endsWith('/') ? 'index.html' : '',
      );
      if (!fs.existsSync(file)) {
        if (!file.endsWith('favicon.ico')) issues.push('missing ' + file);
        return r.abort();
      }
      return r.fulfill({ path: file });
    });
    const p = await ctx.newPage();
    p.setDefaultTimeout(5000);
    p.on('pageerror', (e) => issues.push(e.message));
    const go = async (s) => p.goto(site + s, { waitUntil: 'domcontentloaded' });
    const size = (width) => p.setViewportSize({ width, height: 820 });
    const press = async (...ks) => {
      for (const k of ks) await p.keyboard.press(k);
    };
    const check = async (sel, s) =>
      assert(
        (await p.locator(sel).innerText()).includes(s),
        sel + ' ' + s + ' ' + (await p.locator(sel).innerText()),
      );
    const fits = async (n) => {
      let dims = await p.evaluate(() => [innerWidth, document.documentElement.scrollWidth]);
      assert(dims[0] >= dims[1] - 1, n + ': ' + dims);
    };
    {
      for (const width of [960, 390, 320, 660]) {
        await size(width);
        for (const demo of ['', 'schemas', 'plans', 'agents']) {
          await go('/keyboard/' + (demo ? '?demo=' + demo : ''));
          await p.waitForSelector('#keys button');
          await p.locator('#terminal').focus();
          await fits(demo);
          await press('?');
          assert(await p.locator('#help').isVisible());
          await press('Escape');
          if (demo === 'plans') {
            await press('ArrowDown', 'Enter');
            await check('#review', 'Index Scan');
            await press('ArrowRight');
            await check('#review', 'Index Seek');
            await press('Escape');
          } else if (demo === 'agents') {
            await press('ArrowDown', 'Enter', 'e');
            await p.locator('textarea').fill("UPDATE dbo.Invoices SET Status = 'Paid' WHERE Id = 501;");
            await press('Control+s');
            await check('#review', 'WHERE Id');
            await press('F5', 'Escape', 'x');
            await check('#review', '1 pending');
            await check('#hint', 'Rejected');
            await press('ArrowUp', 'Enter', 'e');
            await p.locator('textarea').fill('SELECT 1;\n'.repeat(90));
            await press('Control+s', 'F5', 'y');
            const confirm = p.locator('#keys [data-key=y]');
            assert(await confirm.isDisabled());
            await check('#hint', 'Scroll to the end');
            await p.locator('#review').evaluate((el) => (el.scrollTop = el.scrollHeight));
            await p.waitForSelector('#keys [data-key=y]:enabled');
            await press('PageUp', 'y');
            await check('#hint', 'Scroll to the end');
            await p.locator('#review').evaluate((el) => (el.scrollTop = el.scrollHeight));
            await confirm.click();
            await check('#hint', 'Simulated');
          } else {
            if (demo === 'schemas') {
              await press('v', 'ArrowDown', 'Enter');
              await check('#detail', '1042');
              await press('Escape', '2', 'ArrowDown', 'v', 'ArrowDown', 'Enter');
              await check('#detail', 'Johan');
              await press('Escape');
            } else {
              await press('ArrowDown', 'ArrowDown', 'v', '/');
              await p.locator('#filter').fill('501');
              await press('Enter');
              await check('#count', '1/8');
              await press('Enter');
              await check('#detail', 'SMTP 550');
              assert(
                await p.locator('#detail').evaluate((e) => e.scrollHeight <= e.clientHeight + 1),
                'clipped row ' + width,
              );
              await press('Escape', 'Escape', 'ArrowDown', 'ArrowRight');
            }
            const before = await p.locator('td.cursor').innerText();
            await press('m');
            await check('#grid', 'SELECT TOP');
            await press('m');
            assert.equal(await p.locator('td.cursor').innerText(), before);
            await press('z');
            assert(!(await p.locator('#objects').isVisible()));
            await press('z');
            await p.locator('[data-table="0"]').dblclick();
            await p.locator('[data-row="1"][data-col="1"]').dblclick();
            await check('#detail', 'Row detail');
            await press('ArrowDown', 'ArrowRight');
            await p.locator('#detail h2 button').click();
            assert(!(await p.locator('#detail').isVisible()));
          }
          await fits(demo);
          await p.locator('#reset').click();
          console.log('PASS', width, demo || 'tables');
        }
      }
      await size(1130);
      await go('/');
      for (const opt of await p.locator('.topics button').all()) {
        await opt.click();
        await p.frameLocator('iframe:not([hidden])').locator('#keys button').first().waitFor();
      }
      assert.equal(await p.locator('iframe').count(), 4);
      await p.locator('.topics button').first().click();
      console.log('PASS embedded');
    }
    {
      let total = 0,
        steps = 0,
        all = new Set();
      for (const name of fs.readdirSync(root + '/docs/manual').filter((n) => n.endsWith('.md'))) {
        let src = fs.readFileSync(root + '/docs/manual/' + name, 'utf8'),
          num = src.split('class="walkthrough"').length - 1;
        await size(1280);
        await go('/docs/' + (name === 'index.md' ? '' : name.slice(0, -3) + '/'));
        await size(375);
        await fits(name);
        await size(1280);
        if (!num) continue;
        await p.waitForSelector('.walkthrough .playback', { state: 'attached' });
        const tours = await p.locator('.walkthrough').all();
        assert.equal(tours.length, num);
        for (const t of tours) {
          const links = await t.locator('li a').all();
          total++;
          for (const [i, l] of links.entries()) {
            await l.click();
            let href = await l.evaluate((e) => e.href);
            all.add(href);
            let im = t.locator('.screen img:not([hidden])');
            await im.evaluate((e) => e.decode());
            assert.equal(await im.getAttribute('src'), href);
            assert.deepEqual(await im.evaluate((e) => [e.naturalWidth, e.naturalHeight]), [1248, 824]);
            assert.equal(await t.locator('.caption').innerText(), await l.getAttribute('title'));
            assert((await l.getAttribute('title')).length > 5, href);
            assert.equal(await t.locator('.playback span').innerText(), i + 1 + ' / ' + links.length);
            steps++;
          }
          await press('Home', 'ArrowRight');
          assert.equal(await links[1].getAttribute('aria-current'), 'step');
          await t.getByText('Back', { exact: true }).click();
          await t.getByText('Next', { exact: true }).click();
          await size(375);
          assert(await t.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), name);
          await size(1280);
        }
        console.log('PASS', name, num);
      }
      console.log('PASS', total, 'walkthroughs', steps, 'steps', all.size, 'images');
      await go('/docs/shortcuts/');
      const filter = p.locator('#shortcut-filter');
      await filter.locator('input').fill('session details');
      await check('article', 'Toggle session details');
      await filter.locator('select').selectOption('navigation');
      await check('#shortcut-filter output', '0 matches');
      await filter.locator('input').fill('sidebar');
      await check('article', 'Temporarily toggle the sidebar');
      await filter.locator('select').selectOption('agents');
      await check('#shortcut-filter output', '0 matches');
      await go('/docs/connections/#sign-in-with-kerberos');
      await p.waitForURL('**/docs/authentication/#sign-in-with-kerberos');
      await go('/docs/');
      const t = p.locator('.walkthrough').first();
      await t.getByText('Play', { exact: true }).click();
      await t.getByText('2 / 5', { exact: true }).waitFor();
      await t.getByText('Pause', { exact: true }).click();
      console.log('PASS play and pause');
    }
    assert.deepEqual(issues, []);
    console.log('PASS no page errors');
  } finally {
    await browser.close();
  }
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
