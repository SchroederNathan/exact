import assert from 'node:assert/strict';

export function declaredSplitFocusTests({ regressionTest, engines, fillFilter, frames }) {
  for (const [width, value, target] of [[599, 'edit', 'Draft'], [900, 'edit', 'Draft'], [900, 'reply', 'Reply']]) {
    regressionTest('split-focus', width, `sends the next key to ${target} at ${width}`, async (page, url) => {
      const field = await fillFilter(page, url, value);
      await page.keyboard.press('Enter');
      await page.keyboard.press('x');
      await frames(page);
      assert.equal(await page.getByLabel(target).inputValue(), 'x');
      assert.ok(await page.getByLabel(target).evaluate(node => node.matches(':focus')));
      assert.equal(await field.inputValue(), value);
      assert.equal(await page.getByTestId('saved').textContent(), '1');
    }, engines);
  }

  async function beforeArrival(page, field) {
    await field.evaluate(node => node.addEventListener('blur', () => {
      requestAnimationFrame(() => { window.beforeArrival = document.activeElement.ariaLabel ?? document.activeElement.tagName; });
    }, { once: true }));
    await page.keyboard.press('Enter');
    await frames(page);
    return page.evaluate(() => window.beforeArrival);
  }
  regressionTest('split-focus', 599, 'uses the filter before paint and waits on a plain push', async (page, url) => {
    const field = await fillFilter(page, url, 'route');
    assert.equal(await beforeArrival(page, field), 'Draft');
    assert.equal(await beforeArrival(page, page.getByLabel('Draft')), 'BODY');
    assert.equal(new URL(page.url()).pathname, '/next');
    assert.ok(await page.getByTestId('next').evaluate(node => node.matches(':focus')));
  }, engines);

  for (const [width, value, pane] of [[900, 'ab', 'sheet'], [599, 'hidden', 'detail']]) {
    regressionTest('split-focus', width, `waits a frame for the ${pane} without visible autofocus`, async (page, url) => {
      const field = await fillFilter(page, new URL(pane === 'sheet' ? '/detail' : '/', url), value);
      assert.equal(await beforeArrival(page, field), 'BODY');
      assert.ok(await page.getByTestId(pane).evaluate(node => node.matches(':focus')));
    }, engines);
  }

  regressionTest('split-focus', 900, 'respects changes before restoring the filter', async (page, url) => {
    const choices = { focus: 'button', overlay: 'body', navigate: '[data-testid=next]' };
    for (const change of [...Object.keys(choices), 'off', 'readonly', 'outside', 'moved']) {
      const field = await fillFilter(page, url, change);
      await field.evaluate((node, change) => node.addEventListener('blur', () => queueMicrotask(() => {
        const button = document.querySelector('[data-testid=detail] button');
        if (change === 'focus') button.focus();
        if (change === 'overlay') document.querySelector('[popover]').showPopover();
        if (change === 'readonly') node.readOnly = true;
        if (change === 'outside') document.documentElement.append(node.closest('[data-route-list]'));
        if (change === 'moved') document.body.append(node);
        if (change === 'navigate') button.click();
      }), { once: true }), change);
      await page.keyboard.press('Enter');
      await frames(page);
      const target = choices[change] ?? '[data-testid=detail]';
      assert.ok(await page.evaluate(selector => document.activeElement.matches(selector), target), change);
      assert.equal(await page.getByTestId('saved').textContent(), '1');
    }
  }, engines);
}
