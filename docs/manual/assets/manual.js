// The links remain a complete, readable sequence when scripting is disabled.
function walkthrough(container) {
  const links = [...container.querySelectorAll("li a")];
  const frames = links.map(link => {
    const image = new Image(1248, 824);
    image.src = link.href;
    image.alt = link.textContent.trim();
    image.hidden = true;
    return image;
  });
  const stage = document.createElement("a");
  stage.className = "screen";
  stage.target = "_blank";
  stage.rel = "noopener";
  stage.title = "View full-size frame in a new tab";
  stage.append(...frames);
  const controls = document.createElement("div");
  controls.className = "playback";
  controls.innerHTML = '<button>Play</button><button>Back</button><button>Next</button><span></span>';
  const [play, back, next] = controls.querySelectorAll("button");
  const count = controls.querySelector("span");
  const caption = document.createElement("div");
  caption.className = "caption";
  container.prepend(stage, controls, caption);
  const captions = links.map(link => {
    const key = link.querySelector("kbd");
    const action = link.lastChild.textContent.trim();
    link.title = action;
    link.setAttribute("aria-label", link.textContent);
    link.replaceChildren(key);
    return action;
  });

  let index = 0;
  let timer;
  function show(step, playing = false) {
    clearTimeout(timer);
    index = step;
    const last = index === frames.length - 1;
    frames.forEach((frame, i) => {
      frame.hidden = i !== index;
      if (i === index) links[i].setAttribute("aria-current", "step");
      else links[i].removeAttribute("aria-current");
    });
    stage.href = links[index].href;
    caption.textContent = captions[index];
    back.disabled = index === 0;
    next.disabled = last;
    count.textContent = (index + 1) + " / " + frames.length;
    play.textContent = playing && !last ? "Pause" : last ? "Replay" : "Play";
    timer = playing && !last ? setTimeout(() => show(index + 1, true), 2300) : null;
  }

  play.onclick = () => show(index === frames.length - 1 ? 0 : index, !timer);
  back.onclick = () => show(index - 1);
  next.onclick = () => show(index + 1);
  links.forEach((link, i) => {
    link.onclick = event => {
      if (event.ctrlKey || event.metaKey || event.shiftKey) return;
      event.preventDefault();
      show(i);
    };
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) show(index);
  });
  show(0, !matchMedia("(prefers-reduced-motion: reduce)").matches && !document.hidden);
}

function shortcutFilter(container) {
  container.innerHTML = '<label>Filter shortcuts<input type="search" placeholder="Try Ctrl+S, export or Results"></label><output></output>';
  const input = container.querySelector("input");
  const output = container.querySelector("output");
  const groups = [...container.closest("article").querySelectorAll("h3")].map(heading => {
    const table = heading.nextElementSibling;
    const rows = [...table.querySelectorAll("tbody tr")];
    return {heading, table, rows};
  });
  input.oninput = () => {
    const words = input.value.toLowerCase().trim().split(/\s+/);
    let count = 0;
    for (const {heading, table, rows} of groups) {
      let matches = 0;
      for (const row of rows) {
        const text = (heading.textContent + " " + row.textContent).toLowerCase();
        row.hidden = !words.every(word => text.includes(word));
        if (!row.hidden) matches++;
      }
      heading.hidden = table.hidden = matches === 0;
      count += matches;
    }
    output.textContent = count === 1 ? "1 shortcut" : count + " shortcuts";
  };
  input.oninput();
}

document.querySelectorAll(".walkthrough").forEach(walkthrough);
const filter = document.getElementById("shortcut-filter");
if (filter) shortcutFilter(filter);
