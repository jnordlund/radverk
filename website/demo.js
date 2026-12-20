(() => {
  const topics = document.querySelector('.topics');
  const frames = new Map();

  function select(button, focus) {
    for (const option of topics.children) option.setAttribute('aria-pressed', option === button);
    for (const [option, frame] of frames) frame.hidden = option !== button;

    // Create each terminal on first use. A hidden frame keeps its own selection and filters.
    const activate = () => {
      const frame = frames.get(button);
      if (!focus || frame.hidden) return;
      const doc = frame.contentDocument;
      const input = doc?.getElementById('filter');
      const target = doc?.querySelector('textarea') ||
        (input && !input.parentElement.hidden ? input : doc?.getElementById('terminal'));
      target?.focus({preventScroll:true});
    };
    if (frames.has(button)) return activate();

    const frame = document.createElement('iframe');
    frames.set(button, frame);
    frame.className = 'keyboard';
    frame.title = 'Radverk demo — ' + button.textContent;
    frame.src = 'keyboard/' + (button.dataset.demo ? '?demo=' + button.dataset.demo : '');
    frame.addEventListener('load', activate, {once:true});
    topics.parentElement.append(frame);
  }

  for (const button of topics.children) {
    button.addEventListener('click', () => select(button, true));
  }
  topics.hidden = false;
  select(topics.firstElementChild, false);
})();
