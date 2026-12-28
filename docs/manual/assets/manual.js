// The links remain a complete, readable sequence when scripting is disabled.
function walkthrough(container) {
  const links = [...container.querySelectorAll("li a")];
  const frames = links.map(link => {
    const image = new Image(1248, 824);
    image.loading = "lazy";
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
    const action = link.textContent.slice(key.textContent.length).trim();
    link.title = action;
    link.setAttribute("aria-label", link.textContent);
    link.replaceChildren(key);
    return action;
  });

  let index = 0;
  let timer;
  let started = false;
  function show(step, playing = false) {
    clearTimeout(timer);
    timer = null;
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
    if (playing && !last) {
      const nextFrame = frames[index + 1];
      nextFrame.loading = "eager";
      // On a slow connection, keep the current frame visible until the next is ready.
      timer = setTimeout(async () => {
        const scheduled = timer;
        try {
          await nextFrame.decode();
          if (scheduled === timer) show(step + 1, true);
        } catch {
          if (scheduled === timer) show(step);
        }
      }, 2300);
    }
  }

  // Keep the keyboard on the selected step when navigating a walkthrough.
  container.addEventListener("keydown", event => {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    if (!links.includes(event.target)) return;
    const steps = { ArrowLeft: index - 1, ArrowRight: index + 1, Home: 0, End: links.length - 1 };
    if (!Object.hasOwn(steps, event.key)) return;
    event.preventDefault();
    started = true;
    show(Math.max(0, Math.min(steps[event.key], links.length - 1)));
    links[index].focus();
  });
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
  show(0);
  // Start each tour once when the reader reaches it. Never resume a manual pause.
  container.addEventListener("click", () => { started = true; }, { once: true });
  const observer = new IntersectionObserver(([entry]) => {
    if (entry.intersectionRatio >= 0.6 && !started && !document.hidden) {
      started = true;
      if (!matchMedia("(prefers-reduced-motion: reduce)").matches) show(0, true);
    } else if (!entry.isIntersecting && timer) {
      show(index);
    }
  }, { threshold: [0, 0.6] });
  observer.observe(container);
}

function shortcutFilter(container) {
  container.innerHTML = '<label>Filter shortcuts<input type="search" placeholder="Try Ctrl+S, export or Results"></label><output></output>';
  const input = container.querySelector("input");
  const output = container.querySelector("output");
  const panel = document.createElement("select");
  panel.setAttribute("aria-label", "Shortcut category");
  panel.add(new Option("All categories", ""));
  container.insertBefore(panel, output);
  const groups = [...container.closest("article").querySelectorAll("h3")].map(heading => {
    // A heading can introduce notes before its table, or just prose.
    const elements = [];
    for (let el = heading.nextElementSibling; el && !/^H[23]$/.test(el.tagName); el = el.nextElementSibling) {
      elements.push(el);
    }
    const rows = elements.flatMap(el => [...el.querySelectorAll("tbody tr")]);
    const name = heading.firstChild.textContent.trim();
    panel.add(new Option(name, heading.id));
    return {heading, elements, rows, name};
  });
  input.oninput = panel.onchange = () => {
    const words = input.value.toLowerCase().trim().split(/\s+/);
    let count = 0;
    for (const {heading, elements, rows, name} of groups) {
      const active = !panel.value || panel.value === heading.id;
      const matches = el => {
        const text = (name + " " + el.textContent).toLowerCase();
        return active && words.every(word => text.includes(word));
      };
      const items = rows.length ? rows : elements;
      let found = 0;
      for (const item of items) {
        item.hidden = !matches(item);
        if (!item.hidden) found++;
      }
      heading.hidden = !found;
      if (rows.length) for (const el of elements) el.hidden = !found;
      count += found;
    }
    output.textContent = count === 1 ? "1 match" : count + " matches";
  };
  input.oninput();
}

document.querySelectorAll(".walkthrough").forEach(walkthrough);
const filter = document.getElementById("shortcut-filter");
if (filter) shortcutFilter(filter);


// Follow existing links into sections that have moved to their own pages.
function followBookmark() {
  const link = document.getElementById(location.hash.slice(1));
  if (link?.matches("a.moved")) location.replace(link.href);
}
window.addEventListener("hashchange", followBookmark);
followBookmark();
