const toc = document.querySelector('.toc');
const search = toc.querySelector('input');
const chapters = toc.querySelector('.chapters');
const links = [...chapters.querySelectorAll('a')];
const headings = [...document.querySelectorAll('article :is(h1,h2,h3)')];
const narrow = window.matchMedia('(max-width: 920px)');

// Keep the chapter list within reach without covering the text on small screens.
function setLayout() {
  toc.open = !narrow.matches;
}
setLayout();
narrow.addEventListener('change', setLayout);
toc.addEventListener('click', event => {
  if (narrow.matches && event.target.closest('a')) toc.open = false;
});
document.addEventListener('click', event => {
  if (narrow.matches && !toc.contains(event.target)) toc.open = false;
});
toc.addEventListener('keydown', event => {
  if (event.key === 'Escape' && narrow.matches && (event.target !== search || !search.value)) {
    toc.open = false;
    toc.querySelector('summary').focus();
  }
});
toc.addEventListener('focusout', event => {
  if (narrow.matches && event.relatedTarget && !toc.contains(event.relatedTarget)) toc.open = false;
});

// Index parameter rows separately. A query can match multiple settings in one section.
const entries = links.map(link => ({title: link.textContent, body: '', target: link.hash}));
let position = 0;
for (const block of document.querySelector('.prose').children) {
  if (block.matches('h2,h3')) position++;
  else if (block.matches('.reference table')) {
    for (const row of block.tBodies[0].rows) {
      entries.push({title: row.cells[0].textContent, target: '#' + row.id,
        body: row.cells[1].textContent + ' · ' + row.cells[2].textContent});
    }
  } else entries[position].body += ' ' + block.textContent.replace(/\s+/g, ' ');
}
const normalize = text => text.toLowerCase().replaceAll('₀', '0').replaceAll('\u00a0', ' ');
search.parentElement.hidden = false;
search.addEventListener('input', () => {
  const query = normalize(search.value.trim());
  for (const link of links) link.hidden = !!query;
  for (const result of chapters.querySelectorAll('.result')) result.remove();
  const status = chapters.querySelector('p');
  status.hidden = true;
  chapters.scrollTop = 0;
  if (!query) return;
  const results = [];
  for (const {title, body, target} of entries) {
    const label = normalize(title);
    const inTitle = label.includes(query);
    const start = normalize(body).indexOf(query);
    if (!inTitle && start < 0) continue;
    const link = document.createElement('a');
    link.href = target;
    link.className = 'result';
    link.textContent = title;
    if (!inTitle) {
      const snippet = document.createElement('small');
      const hit = document.createElement('mark');
      hit.textContent = body.slice(start, start + query.length);
      snippet.append('…' + body.slice(Math.max(0, start - 24), start), hit,
        body.slice(start + query.length, start + query.length + 35) + '…');
      link.append(snippet);
    }
    results.push({link, rank: label === query ? 0 : inTitle ? 1 : 2});
  }
  results.sort((a, b) => a.rank - b.rank);
  status.hidden = results.length > 0;
  chapters.append(...results.map(item => item.link));
});
search.addEventListener('keydown', event => {
  if (event.key === 'Enter' && !event.isComposing) chapters.querySelector('a:not([hidden])')?.click();
});

// Reference sections and version permalinks share IDs in both languages.
function matchLanguageLink() {
  const target = document.querySelector('.reference :target, .history h2:target');
  const section = target && headings.findLast(h => h === target || h.compareDocumentPosition(target) & Node.DOCUMENT_POSITION_FOLLOWING);
  document.querySelector('.language').hash = section?.id || '';
}
window.addEventListener('hashchange', matchLanguageLink);
// On direct navigation the deferred script can run before the browser sets :target.
window.addEventListener('pageshow', matchLanguageLink);

let active;
function highlight() {
  const threshold = narrow.matches ? 94 : 54;
  let index = headings.findLastIndex(heading => heading.getBoundingClientRect().top <= threshold);
  if (innerHeight + scrollY >= document.documentElement.scrollHeight - 2) index = links.length - 1;
  const link = links[Math.max(0, index)];
  if (active === link) return;
  active?.removeAttribute('aria-current');
  active = link;
  link.setAttribute('aria-current', 'location');
  if (!toc.open || search.value || chapters.contains(document.activeElement)) return;
  const item = link.getBoundingClientRect();
  const box = chapters.getBoundingClientRect();
  if (item.top < box.top || item.bottom > box.bottom) chapters.scrollTop += item.top - box.top - box.height / 3;
}
window.addEventListener('scroll', highlight, {passive: true});
window.addEventListener('resize', highlight);
highlight();
