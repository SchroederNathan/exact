import {expect, test} from 'bun:test';
import {exerciseSource} from './support/exercise-source.mjs';

const app = failed => `type Ack = { error: string }

api desk:
  url "https://desk.example"
  source decide(id: string) -> Ack:
    post "/decide"
    body json
  source revoke(id: string) -> Ack:
    post "/revoke"
    body json

component App:
  state log = ""
  mutation decided as shape Ack then noteError${failed}
  mutation revoked as shape Ack queue then noteError
  mutation quiet as shape Ack then done
  action noteError(r: Ack):
    log = \`\${log}\${r.error},\`
  action done:
    log = \`\${log}done,\`
  action decide:
    send decided = desk.decide("a")
  action clear:
    decided = none
  action revoke:
    send revoked = desk.revoke("b")
  action plain:
    send quiet = desk.revoke("c")
  view:
    column:
      button "Decide" press=decide
      button "Clear" press=clear
      button "Revoke" press=revoke
      button "Plain" press=plain
      text log testId="log"
      text \`\${match decided { case some(r) => r.error, case none => "empty" }}\` testId="slot"
`;

const FAILED = `
    on failed(e):
      log = \`\${log}\${e.code},\``;

const reads = page => (id, text) => page.getByTestId(id).and(page.getByText(text, {exact: true})).waitFor();

for (const failed of ['', FAILED]) {
  test('a shared handler gets each reply' + (failed && ' beside a failure handler'), () =>
    exerciseSource(app(failed), [[], ['--dev']], async (page, {click}) => {
      const answers = [], shows = reads(page);
      await page.route('https://desk.example/**', route => route.fulfill(answers.shift()));
      const press = async (name, answer) => {
        answers.push(typeof answer === 'number' ? {status: answer} : {json: {error: answer}});
        await click(name);
      };
      await page.goto('https://app.test/');
      await press('Decide', 'no');
      await shows('log', 'no,');
      await press('Revoke', 'late');
      await shows('log', 'no,late,');
      await press('Plain', 'unread');
      await shows('log', 'no,late,done,');
      if (failed) {
        await press('Decide', 500);
        await shows('log', 'no,late,done,error,');
      }
    }), 60000);
}

test('the handler keeps its reply when the mutation is cleared before it runs', () =>
  exerciseSource(app(''), [['--dev']], async (page, {click}) => {
    const shows = reads(page), held = Promise.withResolvers();
    await page.route('https://desk.example/**', route => held.resolve(route));
    await page.goto('https://app.test/');
    await click('Decide');
    await held.promise;
    const between = await page.evaluate(() => {
      const {exact} = document.body, read = id => document.querySelector(`[data-testid=${id}]`).textContent;
      exact.deferLanding = true;
      exact.deliver(exact.capabilities.at(-1), {status: 200, body: '{"error":"kept"}'});
      const landed = read('slot');
      [...document.querySelectorAll('button')].find(b => b.textContent === 'Clear').click();
      return [landed, read('slot'), read('log')];
    });
    expect(between).toEqual(['kept', 'empty', '']);
    await page.evaluate(() => { document.body.exact.deferLanding = false; });
    await shows('log', 'kept,');
  }), 60000);

const routed = `type Ack = { error: string }
type Item = { id: string, start: number }

api desk:
  url "https://desk.example"
  source decide(id: string) -> Ack:
    post "/decide"
    body json

routes nav:
  board "/" Board render=build
  about "/about" About render=build
  notfound render=build

component App:
  view:
    column:
      outlet

component About:
  view:
    text "About"

component Child(id: string, start: number):
  state log = ""
  derive key = \`\${id}:\${start}\`
  mutation sent as shape Ack
    then landed
    on failed(e):
      log = \`\${key} \${start} \${e.code}\`
  action ask:
    send sent = desk.decide(id)
  action landed:
    log = \`\${key} \${start} \${sent?.error ?? ""}\`
  view:
    column:
      button \`Send \${id}\` press=ask
      text log testId=id

component Board:
  state item: Item? = some(Item(id="one", start=1))
  state rows: Item[] = [Item(id="two", start=2)]
  view:
    column:
      match item:
        some(it):
          Child(id=it.id, start=it.start)
          for row in rows key=row.id:
            if row.start > it.start:
              Child(id=row.id, start=it.start)
        none:
          text "empty"
`;

test('a handler in a row of a routed page reads the values of the row', () =>
  exerciseSource(routed, [[], ['--dev']], async (page, {click}) => {
    const answers = [{json: {error: 'yes'}}, {status: 500}], shows = reads(page);
    await page.route('https://desk.example/**', route => route.fulfill(answers.shift()));
    await page.goto('https://app.test/');
    await click('Send one');
    await shows('one', 'one:1 1 yes');
    await click('Send two');
    await shows('two', 'two:1 1 error');
  }), 60000);

// Only the reply reads the position of a row.
const rows = (routes, view) => `type Ack = { error: string }
type Group = { id: string, tick: number }

api desk:
  url "https://desk.example"
  source decide(id: string) -> Ack:
    post "/decide"
    body json

${routes}component Board:
  state groups: Group[] = [Group(id="a", tick=1), Group(id="b", tick=5)]
  view:
    column:
      for group, at in groups key=group.id:
${view}
component Editor(value: number, id: string):
  state note = ""
  mutation sent as shape Ack
    then landed
    on failed(e):
      note = \`failed \${value}\`
  action ask:
    send sent = desk.decide("a")
  action landed:
    note = \`done \${value}\`
  view:
    column:
      button \`Send \${id}\` press=ask
      text note testId=id
`;
const ROUTES = `routes nav:
  board "/" Board render=build
  about "/about" About render=build
  notfound render=build

component App:
  view:
    column:
      outlet

component About:
  view:
    text "About"

`;
const LISTS = {
  'its own position': [`        for item, idx in range(2) key=item:
          Editor(value=group.tick + idx, id=\`\${group.id}\${item}\`)`, {a0: 1, a1: 2, b1: 6}],
  'the position of the outer row': [`        for item in range(2) key=item:
          Editor(value=at * 10 + item, id=\`\${group.id}\${item}\`)`, {a0: 0, a1: 1, b1: 11}],
  'a name around the inner list': [`        let reported = group.tick * 10
        for item, idx in range(2) key=item:
          Editor(value=reported + idx, id=\`\${group.id}\${item}\`)`, {a0: 10, a1: 11, b1: 51}],
  'no position': [`        for item in range(2) key=item:
          Editor(value=group.tick + item, id=\`\${group.id}\${item}\`)`, {a0: 1, a1: 2, b1: 6}],
};
for (const [reading, [view, values]] of Object.entries(LISTS)) {
  for (const [kind, routes] of [['page', ''], ['routed page', ROUTES]]) {
    test(`a reply in a list of a list reads ${reading} on a ${kind}`, () =>
      exerciseSource(rows(routes, view), [[], ['--dev']], async (page, {click}) => {
        const shows = reads(page);
        let answer;
        await page.route('https://desk.example/**', route => route.fulfill(answer));
        await page.goto('https://app.test/');
        for (const [id, value] of Object.entries(values)) {
          answer = {json: {error: ''}};
          await click(`Send ${id}`);
          await shows(id, `done ${value}`);
          answer = {status: 500};
          await click(`Send ${id}`);
          await shows(id, `failed ${value}`);
        }
      }), 60000);
  }
}

test('a page with two readers of a nested table loads and saves', () =>
  exerciseSource(`type Row = { id: string }
type Group = { title: string, items: Row[] }
fn groups() -> Group[] = [
  Group(title="North entrance of the station by the ticket office and platform", items=[Row(id="a"), Row(id="b")]),
  Group(title="West entrance of the station by the taxi stand and bus terminal", items=[Row(id="c"), Row(id="d")])
]
source load() -> Row[]:
  url "https://app.test/rows"
source save() -> string:
  url "https://app.test/save"
  method "POST"
component App:
  resource rows = load() as shape Row[] else empty()
  mutation saved as shape string
  action submit:
    send saved = save()
  derive q = rows.length > 1 ? "a" : "d"
  derive group = groups().filter(x => x.items.map(y => y.id).includes(q)).map(x => x.title).join(",")
  derive titles = groups().map(x => x.title + q).join(",")
  view:
    column:
      button "Save" press=submit
      text group testId="group"
      text titles testId="titles"
      text (saved ?? "Waiting")
`, [[], ['--dev']], async (page, {show}) => {
    const requests = [];
    await page.route('https://app.test/{rows,save}', route => {
      const read = route.request().url().endsWith('/rows');
      requests.push(route.request().method());
      return route.fulfill({json: read ? [{id:'a'}, {id:'b'}] : 'Saved'});
    });
    await page.goto('https://app.test/');
    await page.getByTestId('group').filter({hasText:'North'}).waitFor();
    expect(await page.getByTestId('titles').textContent()).toContain('platforma,West');
    await page.getByRole('button', {name:'Save'}).press('Enter');
    await show('Saved');
    expect(requests).toEqual(['GET', 'POST']);
  }), 30000);

test('a refresh compares the list of a reply once for all the rows that keep the reply', () =>
  exerciseSource(`routes nav:
  tab home "/" render=client
  tab help "/help" render=client
type Item = { id: string, price: number }
type Shelf = { items: Item[], currency: string, unit: string }
source load() -> Shelf:
  url "https://app.test/shelf"
component App:
  resource shelf = load() as shape Shelf else empty()
  state asked = 0
  action again:
    asked = asked + 1
    refresh shelf
  view:
    main navigationKey=top(nav).url:
      button "Again" press=again
      text asked.toString()
      for id in range(40) key=id:
        column:
          text shelf.currency
          text shelf.unit testId=\`unit-\${id}\`
`, [[]], async (page, {click}) => {
    // The lists differ only in the last price, which nothing else on the page can equal.
    let price = 1e6;
    await page.route('https://app.test/shelf', route => {
      const items = Array.from({length: 512}, (_, id) => ({id: `${id}`, price: id < 511 ? id : ++price}));
      return route.fulfill({json: {items, currency: 'EUR', unit: `kg ${price}`}});
    });
    await page.addInitScript(() => {
      const is = Object.is;
      globalThis.comparisons = 0;
      Object.is = (a, b) => {
        if (a > 1e6 && b > 1e6) globalThis.comparisons++;
        return is(a, b);
      };
    });
    const last = unit => page.getByTestId('unit-39').filter({hasText: unit}).waitFor();
    await page.goto('https://app.test/');
    await last('kg 1000001');
    await page.evaluate(() => { globalThis.comparisons = 0; });
    await click('Again');
    await last('kg 1000002');
    const comparisons = await page.evaluate(() => globalThis.comparisons);
    expect(comparisons).toBeGreaterThan(0);
    expect(comparisons).toBeLessThan(5);
  }), 30000);
