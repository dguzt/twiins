const STILL = matchMedia('(prefers-reduced-motion: reduce)').matches;
const ICONS = {
  prev: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M15 6l-6 6 6 6"/></svg>',
  next: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 6l6 6-6 6"/></svg>',
  pause: '<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><rect x="6" y="5" width="4" height="14" rx="1"/><rect x="14" y="5" width="4" height="14" rx="1"/></svg>',
  play: '<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M7 5l12 7-12 7z"/></svg>',
};

const escape = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;');
const markdown = (text: string) => escape(text).split('\n').map((line) => {
  const inline = line.replace(/`([^`]+)`/g, '<span class="md-code">`$1`</span>');
  if (line.startsWith('#')) return `<span class="md-heading">${inline}</span>`;
  if (line.startsWith('- ')) return `<span class="md-bullet">-</span>${inline.slice(1)}`;
  return inline;
}).join('\n');
const render = (node: HTMLElement, text: string) => {
  if (node.dataset.format === 'md') node.innerHTML = markdown(text); else node.textContent = text;
};

type Step = { caption: string; hold: number };
type Scene = { step: number; playing: boolean; timer?: number };

const typeInto = (node: HTMLElement, text: string, step: number, scene: Scene) => {
  const speed = text.length > 40 ? 12 : 90;
  render(node, '');
  node.classList.add('caret');
  if (STILL) { render(node, text); node.classList.remove('caret'); return; }
  let shown = 0;
  const tick = () => {
    if (scene.step !== step) return;
    shown += 1;
    render(node, text.slice(0, shown));
    if (shown < text.length) setTimeout(tick, speed); else node.classList.remove('caret');
  };
  setTimeout(tick, 350);
};

const marksFor = (node: HTMLElement) => (node.dataset.marks || '').split(' ').filter(Boolean).map((pair) => {
  const [name, at] = pair.split(':');
  return { name, at: Number(at) };
});

const textFor = (node: HTMLElement) => node.dataset.type
  ?? document.querySelector<HTMLElement>(`[data-template="${node.dataset.typeTemplate}"]`)?.textContent?.trim()
  ?? '';

const setUp = (root: HTMLElement) => {
  const player = document.querySelector<HTMLElement>(`.player[data-for="${root.id}"]`)!;
  const steps: Step[] = Array.from(player.querySelectorAll<HTMLLIElement>('ol li')).map((li) => ({ caption: li.innerHTML, hold: Number(li.dataset.hold) }));
  const caption = player.querySelector<HTMLElement>('.caption')!;
  const controls = player.querySelector<HTMLElement>('.controls')!;
  controls.innerHTML = `<button class="nav" type="button" data-go="-1" aria-label="Previous step">${ICONS.prev}</button>
    <div class="dots">${steps.map((_, i) => `<button type="button" data-to="${i}" aria-label="Step ${i + 1}"></button>`).join('')}</div>
    <button class="nav" type="button" data-go="1" aria-label="Next step">${ICONS.next}</button>
    <button class="nav" type="button" data-toggle aria-label="Pause">${ICONS.pause}</button>`;
  const scene: Scene = { step: 0, playing: !STILL };

  const show = (step: number) => {
    scene.step = step;
    clearTimeout(scene.timer);
    root.querySelectorAll<HTMLElement>('[data-at]').forEach((node) => {
      const at = Number(node.dataset.at);
      const until = node.dataset.until ? Number(node.dataset.until) : Infinity;
      const visible = step >= at && step < until;
      if (node.dataset.delay && visible && !node.classList.contains('in') && step === at && !STILL) {
        node.style.opacity = '0';
        setTimeout(() => { if (scene.step === step) node.style.opacity = ''; }, Number(node.dataset.delay));
      }
      node.classList.toggle('in', visible);
      node.hidden = !visible && node.tagName !== 'LI' && !node.classList.contains('md') && !node.classList.contains('dock-ic');
      node.classList.toggle('fresh', node.tagName === 'LI' && step === at);
    });
    root.querySelectorAll<HTMLElement>('[data-marks]').forEach((node) => {
      marksFor(node).forEach(({ name, at }) => node.classList.toggle(name, step >= at));
    });
    root.querySelectorAll<HTMLElement>('[data-type], [data-type-template]').forEach((node) => {
      const text = textFor(node);
      const at = Number(node.dataset.step);
      if (step === at) typeInto(node, text, step, scene);
      else { node.classList.remove('caret'); render(node, step > at ? text : ''); }
    });
    caption.innerHTML = steps[step].caption;
    controls.querySelectorAll('[data-to]').forEach((dot, i) => {
      if (i === step) dot.setAttribute('aria-current', 'step'); else dot.removeAttribute('aria-current');
    });
    if (scene.playing) {
      const last = step === steps.length - 1;
      scene.timer = window.setTimeout(() => show(last ? 0 : step + 1), steps[step].hold + (last ? 1500 : 0));
    }
  };

  const setPlaying = (playing: boolean) => {
    scene.playing = playing;
    const toggle = controls.querySelector<HTMLElement>('[data-toggle]')!;
    toggle.innerHTML = playing ? ICONS.pause : ICONS.play;
    toggle.setAttribute('aria-label', playing ? 'Pause' : 'Play');
    show(scene.step);
  };

  controls.addEventListener('click', (event) => {
    const button = (event.target as HTMLElement).closest('button');
    if (!button) return;
    if (button.dataset.go) { setPlaying(false); show(Math.min(steps.length - 1, Math.max(0, scene.step + Number(button.dataset.go)))); }
    if (button.dataset.to) { setPlaying(false); show(Number(button.dataset.to)); }
    if (button.hasAttribute('data-toggle')) setPlaying(!scene.playing);
  });

  if (STILL) { setPlaying(false); show(steps.length - 1); return; }
  scene.playing = false;
  show(0);
  new IntersectionObserver((entries, watcher) => {
    if (entries[0].isIntersecting) { watcher.disconnect(); setPlaying(true); }
  }, { threshold: 0.4 }).observe(root);
};

document.querySelectorAll<HTMLElement>('.scene').forEach(setUp);

const reveal = new IntersectionObserver((entries) => {
  entries.forEach((entry) => {
    if (entry.isIntersecting) { entry.target.classList.add('seen'); reveal.unobserve(entry.target); }
  });
}, { threshold: 0.35 });
document.querySelectorAll('.reveal').forEach((node) => (STILL ? node.classList.add('seen') : reveal.observe(node)));
