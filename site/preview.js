// The static HTML already has usable proxy links, even before scripts load.
const routes = document.querySelector('.routes fieldset');
const proxy = routes.querySelector('input[checked]').value;
const downloads = [...document.querySelectorAll(`#downloads a[href^="${proxy}"]`)]
  .map(link => [link, link.href.slice(proxy.length)]);
function applyRoute() {
  const prefix = routes.querySelector('input:checked').value;
  for (const [link, url] of downloads) link.href = prefix + url;
}
routes.addEventListener('change', applyRoute);
window.addEventListener('pageshow', applyRoute);
routes.hidden = false;

// The two home pages share the four section IDs in the main navigation.
const sections = [...nav.querySelectorAll('a[href^="#"]')];
function matchSection() {
  const current = sections.find(link => link.hash === location.hash);
  for (const link of sections) {
    if (link === current) link.setAttribute('aria-current', 'location');
    else link.removeAttribute('aria-current');
  }
  document.querySelector('.language').hash = current?.hash || '';
}
window.addEventListener('hashchange', matchSection);
window.addEventListener('pageshow', matchSection);

const preview = document.querySelector('#workbench');
const tabs = [...preview.querySelectorAll('.tabs a')];
const shot = preview.querySelector('#shot');
const openImage = preview.querySelector('.open');
const dialog = preview.querySelector('dialog');
const zoom = dialog.querySelector('.zoom');
const large = zoom.querySelector('img');
const magnify = dialog.querySelector('.magnify');
let current = 0;

function show(index) {
  current = (index + tabs.length) % tabs.length;
  const view = tabs[current];
  for (const tab of tabs) {
    tab.setAttribute('aria-current', String(tab === view));
    tab.tabIndex = tab === view ? 0 : -1;
  }
  shot.src = openImage.href = view.href;
  shot.alt = `${view.textContent} — ${view.dataset.caption}`;
  const number = value => String(value).padStart(2, '0');
  preview.querySelector('.index').textContent = `${number(current + 1)} / ${number(tabs.length)}`;
  preview.querySelector('.view strong').textContent = view.textContent;
  preview.querySelector('.caption').textContent = view.dataset.caption;
  dialog.querySelector('strong').textContent = view.textContent;
  large.src = view.href;
  large.alt = shot.alt;
}

tabs.forEach((tab, index) => tab.addEventListener('click', event => {
  if (event.metaKey || event.ctrlKey || event.shiftKey) return;
  event.preventDefault();
  show(index);
}));
preview.querySelectorAll('.prev').forEach(button => button.addEventListener('click', () => show(current - 1)));
preview.querySelectorAll('.next').forEach(button => button.addEventListener('click', () => show(current + 1)));
preview.addEventListener('keydown', event => {
  if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
  if (event.target === zoom && zoom.classList.contains('large')) return;
  if (tabs.includes(event.target) && ['Home', 'End'].includes(event.key)) {
    event.preventDefault();
    show(event.key === 'Home' ? 0 : tabs.length - 1);
    tabs[current].focus();
    return;
  }
  if (!['ArrowLeft', 'ArrowRight'].includes(event.key)) return;
  event.preventDefault();
  show(current + (event.key === 'ArrowLeft' ? -1 : 1));
  if (tabs.includes(event.target)) tabs[current].focus();
});

function expand(event) {
  if (event.metaKey || event.ctrlKey || event.shiftKey) return;
  event.preventDefault();
  dialog.showModal();
  setZoom(dialog.clientWidth < 760);
  if (zoom.classList.contains('large')) {
    // Start at the left edge of the analysis pane, past the native Runs sidebar.
    zoom.scrollLeft = large.clientWidth * 238 / 1440;
    zoom.scrollTop = 0;
  }
}

openImage.addEventListener('click', expand);
preview.querySelector('.expand').addEventListener('click', expand);
dialog.querySelector('.close').addEventListener('click', () => dialog.close());
dialog.addEventListener('click', event => {
  if (event.target === dialog) dialog.close();
});
function setZoom(enabled, x = .5, y = .5) {
  magnify.setAttribute('aria-pressed', String(enabled));
  zoom.classList.toggle('large', enabled);
  if (enabled) {
    zoom.scrollLeft = x * large.clientWidth - zoom.clientWidth / 2;
    zoom.scrollTop = y * large.clientHeight - zoom.clientHeight / 2;
  }
}

magnify.addEventListener('click', () => setZoom(!zoom.classList.contains('large')));
large.addEventListener('click', event => {
  setZoom(!zoom.classList.contains('large'), event.offsetX / large.clientWidth, event.offsetY / large.clientHeight);
});

show(0);
preview.querySelector('.controls').hidden = false;
