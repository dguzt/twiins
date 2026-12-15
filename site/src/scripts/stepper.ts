const paintTree = (root: HTMLElement, step: number) => {
  root.querySelectorAll<HTMLElement>('.tree li').forEach((row) => {
    if (row.dataset.at) {
      const at = Number(row.dataset.at);
      row.classList.toggle('future', at > step);
      row.classList.toggle('now', at === step);
    }
    if (row.dataset.states) {
      const [classes = '', tag = ''] = row.dataset.states.split(';')[step - 1].split('|');
      row.className = classes;
      row.querySelector('.tag')!.textContent = tag;
    }
  });
};

document.querySelectorAll<HTMLElement>('[data-stepper]').forEach((root) => {
  const tabs = Array.from(root.querySelectorAll<HTMLButtonElement>('[role="tab"]'));
  const panels = Array.from(root.querySelectorAll<HTMLElement>('[role="tabpanel"]'));
  const count = root.querySelector<HTMLElement>('[data-count]')!;
  const [back, next] = Array.from(root.querySelectorAll<HTMLButtonElement>('[data-go]'));
  let current = 0;

  const show = (index: number) => {
    current = index;
    tabs.forEach((tab, i) => {
      tab.setAttribute('aria-selected', String(i === index));
      tab.tabIndex = i === index ? 0 : -1;
      tab.classList.toggle('done', i < index);
    });
    panels.forEach((panel, i) => panel.classList.toggle('on', i === index));
    paintTree(root, index + 1);
    count.textContent = count.dataset.template!.replace('{n}', String(index + 1)).replace('{total}', String(tabs.length));
    back.disabled = index === 0;
    next.disabled = index === tabs.length - 1;
  };

  tabs.forEach((tab, i) => tab.addEventListener('click', () => show(i)));
  root.querySelector('[role="tablist"]')!.addEventListener('keydown', (event) => {
    const move = { ArrowRight: 1, ArrowLeft: -1 }[(event as KeyboardEvent).key];
    if (!move) return;
    const index = (current + move + tabs.length) % tabs.length;
    show(index);
    tabs[index].focus();
  });
  back.addEventListener('click', () => show(Math.max(0, current - 1)));
  next.addEventListener('click', () => show(Math.min(tabs.length - 1, current + 1)));
  show(0);
});

const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
const reveal = new IntersectionObserver((entries) => {
  entries.forEach((entry) => {
    if (entry.isIntersecting) { entry.target.classList.add('seen'); reveal.unobserve(entry.target); }
  });
}, { threshold: 0.35 });
document.querySelectorAll('.reveal').forEach((node) => (still ? node.classList.add('seen') : reveal.observe(node)));
