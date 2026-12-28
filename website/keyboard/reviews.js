// Both views use fixed sample data. No connection or SQL execution is involved.
function panel(title, content, active = false) {
  return `<section class="panel ${active ? 'active' : ''}">
    <div class="label"><span>${title}</span></div>${content}</section>`;
}

function fields(entries) {
  return '<dl>' + entries.map(([name, value]) => `<dt>${name}</dt><dd>${value}</dd>`).join('') + '</dl>';
}

function button(key, text, attrs = '') {
  return `<button tabindex="-1" data-key="${key}" ${attrs}>${text}</button>`;
}

function item(index, selected, cells, style = '') {
  return button('select-' + index, cells.map(cell => `<span>${cell}</span>`).join(''),
    `class="item ${style} ${index === selected ? 'chosen' : ''}" aria-pressed="${index === selected}"`);
}

function move(key, index, length) {
  if (key === 'ArrowDown') return Math.min(index + 1, length - 1);
  if (key === 'ArrowUp') return Math.max(index - 1, 0);
  if (key.startsWith('select-')) return Number(key.slice(7));
  return index;
}

const navigation = [['ArrowUp'], ['ArrowDown']];
const back = ['Escape', 'Back'];
const commonHelp = [
  ['Esc', 'Go back one step'],
  ['Tab', 'Move focus out of the terminal']
];

const operators = [
  { name:'Join', sides:[
    { method:'Nested Loops', input:'Orders → Customers', estimate:12, rows:10, cost:0.18 },
    { method:'Hash Match', input:'Customers → Orders', estimate:10, rows:10, cost:0.05 }
  ]},
  { name:'Orders', sides:[
    { method:'Index Scan', input:'dbo.Orders.PK_Orders', estimate:25000, rows:26000, cost:0.9 },
    { method:'Index Seek', input:'dbo.Orders.IX_Orders_Date', estimate:10, rows:10, cost:0.09 }
  ]},
  { name:'Customers', sides:[
    { method:'Index Seek', input:'dbo.Customers.PK_Customers', estimate:12, rows:10, cost:0.08 },
    { method:'Index Seek', input:'dbo.Customers.PK_Customers', estimate:10, rows:10, cost:0.03 }
  ]}
];

const format = value => value.toLocaleString('en-US');

function metric(label, a, b) {
  return `<div class="heading metrics"><span>${label}</span><span>${format(a)}</span>
    <span>${format(b)}</span><span class="num">${format(b - a)}</span></div>`;
}

function plans(view) {
  let index, side;
  return {
    title: 'Which plan reads fewer orders?',
    shortcuts: [],
    help: fields([
      ['↑ ↓', 'Select an operator in the comparison'],
      ['Enter', 'Inspect the selected operator'],
      ['← →', 'Switch between plans A and B'],
      ...commonHelp
    ]),
    reset() { index = 0; side = null; },
    keys() {
      return side === null ? [...navigation, ['Enter', 'Details']]
        : [['ArrowLeft', 'Plan A'], ['ArrowRight', 'Plan B'], back];
    },
    action(key) {
      if (key === 'Escape') side = null;
      else if (key === 'ArrowLeft') side = 0;
      else if (key === 'ArrowRight') side = 1;
      else if (side === null) {
        if (key === 'Enter' || key === 'select-' + index) side = 0;
        else index = move(key, index, operators.length);
      }
    },
    render() {
      const { name, sides } = operators[index];
      const [a, b] = sides;
      const metrics = panel(name + ' · DEV / Shop', '<div class="heading metrics"><span>Metric</span><span>A</span><span>B</span><span>Δ B − A</span></div>'
        + metric('Actual rows', a.rows, b.rows) + metric('Est. rows', a.estimate, b.estimate)
        + metric('Est. cost', a.cost, b.cost));
      if (side !== null) {
        const op = sides[side];
        const tabs = ['A · Baseline', 'B · Comparison'].map((text, i) =>
          button(i ? 'ArrowRight' : 'ArrowLeft', text, `aria-pressed="${side === i}"`)).join('');
        view.innerHTML = panel('Compare plans · Operator details', `<div class="switch">${tabs}</div>` + fields([
          ['PhysicalOp', op.method], ['Argument', op.input], ['Rows', `<strong class="num">${format(op.rows)}</strong>`]
        ]), true) + metrics;
        if (index !== 1) return 'Press Esc and select Orders to compare how each plan accesses the table.';
        return side ? 'Plan B’s index seek returned 10 rows. Press ← to compare with the scan.'
          : 'The scan returned 26,000 rows. Press → to inspect plan B.';
      }

      const list = operators.map((op, i) => item(i, index, [op.name, ...op.sides.map(s => s.method)])).join('');
      view.innerHTML = panel('Compare plans · Differences',
        '<div class="heading"><span>Operator</span><span>A · Baseline</span><span>B · Comparison</span></div>' + list, true)
        + metrics;
      return index === 1 ? 'Press Enter to inspect the Orders scan, then → to compare the seek.'
        : 'Select Orders with ' + (index === 0 ? '↓' : '↑') + ' to find the biggest change in row count.';
    }
  };
}

const proposals = [
  { id:'invoice-lookup-01', reason:'Speed up invoice lookup by customer.',
    sql:'CREATE INDEX IX_Invoices_Customer\nON dbo.Invoices(CustomerId);',
    hint:'This adds an index on CustomerId. Press x to reject or F5 to review execution.' },
  { id:'mark-paid-02', reason:'Mark invoice 501 as paid.',
    sql:"UPDATE dbo.Invoices\nSET Status = 'Paid';",
    hint:'Missing WHERE! This would mark every invoice as paid. Press x to reject it.' }
];

function agents(view) {
  let index, screen, decisions, drafts;
  return {
    title: 'Would you run this SQL?',
    get confirming() { return screen === 'confirm'; },
    get canConfirm() {
      return this.confirming && view.clientHeight > 0 &&
        view.scrollTop + view.clientHeight >= view.scrollHeight - 1;
    },
    get editing() { return screen === 'edit'; },
    get shortcuts() {
      if (screen === 'edit') return [];
      if (screen === 'review' && !decisions[index]) return ['3', 'x', 'e', 'F5'];
      return screen === 'confirm' ? ['y'] : ['3'];
    },
    help: fields([
      ['3', 'Return to Inbox'],
      ['↑ ↓', 'Choose a proposal'],
      ['Enter', 'Inspect the selected SQL'],
      ['x', 'Reject the open proposal'],
      ['e', 'Edit a local draft'],
      ['Ctrl+S', 'Keep the draft for review'],
      ['F5', 'Review simulated execution'],
      ['PgDn', 'Read to the end of a long draft'],
      ['y', 'Confirm the simulation only'],
      ...commonHelp
    ]),
    reset() { index = 0; screen = 'list'; decisions = []; drafts = proposals.map(p => p.sql); },
    keys() {
      if (screen === 'list') return [...navigation, ['Enter', 'Review']];
      if (screen === 'edit') return [['Ctrl+S', 'Keep draft'], ['Escape', 'Discard']];
      if (screen === 'confirm') return [['y', 'Simulate'], ['Escape', 'Cancel']];
      if (decisions[index]) return [back];
      return [['x', 'Reject'], ['e', 'Edit'], ['F5', 'Review execution'], back];
    },
    action(key) {
      if (screen === 'list') {
        if (key === 'Enter' || key === 'select-' + index) screen = 'review';
        else index = move(key, index, proposals.length);
      } else if (screen === 'edit') {
        const sql = view.querySelector('textarea').value;
        if (key === 'Ctrl+S' && sql.trim()) drafts[index] = sql;
        if (key === 'Escape' || (key === 'Ctrl+S' && sql.trim())) screen = 'review';
      } else if (screen === 'confirm') {
        if (key === 'y' && !this.canConfirm) return;
        if (key === 'y') decisions[index] = 'Simulated';
        if (key === 'Escape' || key === 'y') screen = 'review';
      } else if (key === 'Escape' || key === '3') screen = 'list';
      else if (!decisions[index]) {
        if (key === 'e') screen = 'edit';
        if (key === 'x') {
          decisions[index] = 'Rejected';
          screen = 'list';
        }
        if (key === 'F5') screen = 'confirm';
      }
    },
    render() {
      const proposal = proposals[index];
      const status = decisions[index];
      const context = fields([
        ['Session', '#1 MCP · SQL helper'], ['Target', 'DEV · billing · localhost:1433 / Billing'],
        ['Agent explanation (untrusted)', proposal.reason]
      ]);
      if (screen === 'list') {
        const list = proposals.map((p, i) => item(i, index, [p.id, 'Billing', decisions[i] || 'Pending'], 'proposal')).join('');
        const pending = proposals.filter((_, i) => !decisions[i]).length;
        view.innerHTML = panel('Local agents · 3 Inbox (' + pending + ' pending)', list, true) + panel(proposal.id, context);
        if (status) return status + '. No SQL was sent. Press Enter to inspect the decision.';
        return 'Use ↑ or ↓ to choose a proposal. Press Enter to check the SQL against the request.';
      }
      if (screen === 'edit') {
        if (!view.querySelector('textarea')) {
          view.innerHTML = panel(proposal.id, context) + panel('Editing draft',
            '<textarea id="draft" aria-label="SQL draft" rows="4" maxlength="2048" spellcheck="false"></textarea>', true);
          const editor = view.querySelector('textarea');
          editor.value = drafts[index];
          editor.focus({preventScroll:true});
          editor.setSelectionRange(editor.value.length, editor.value.length);
        }
        return 'Edit the SQL locally. Ctrl+S keeps a nonempty draft. Esc discards your edits.';
      }
      const confirm = screen === 'confirm';
      const title = confirm ? 'Confirm · simulation only' : (status || 'Pending') + ' · ' + proposal.id;
      const edited = drafts[index] !== proposal.sql;
      view.innerHTML = panel(title, context) + panel(edited ? 'SQL · local draft' : 'SQL · proposed',
        '<pre class="sql"></pre>', true);
      view.querySelector('pre').textContent = drafts[index];
      if (status) return status + '. No SQL was sent. Press Esc to return to Inbox.';
      if (confirm) return 'Simulate this change in Billing? Press y to confirm or Esc to cancel. No SQL will be sent.';
      if (edited) return 'Check the draft against the request. Press e to edit, x to reject or F5 to review execution.';
      return proposal.hint;
    }
  };
}

export function createReview(demo, view) {
  return demo === 'plans' ? plans(view) : agents(view);
}
