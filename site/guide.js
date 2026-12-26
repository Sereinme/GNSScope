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
  if (event.key === 'Escape' && narrow.matches && !search.value) {
    toc.open = false;
    toc.querySelector('summary').focus();
  }
});

const sections = links.map(link => link.textContent);
let position = 0;
for (const block of document.querySelector('.prose').children) {
  if (block.matches('h2,h3')) position++;
  else sections[position] += ' ' + block.textContent.replace(/\s+/g, ' ');
}
search.parentElement.hidden = false;
search.addEventListener('input', () => {
  const query = search.value.trim().toLowerCase();
  links.forEach((link, index) => {
    const text = sections[index];
    const match = text.toLowerCase().indexOf(query);
    link.hidden = match === -1;
    link.querySelector('small')?.remove();
    if (match > 0 && match >= link.textContent.length) {
      const result = document.createElement('small');
      const hit = document.createElement('mark');
      hit.textContent = text.slice(match, match + query.length);
      result.append('…' + text.slice(Math.max(0, match - 24), match), hit,
        text.slice(match + query.length, match + query.length + 35) + '…');
      link.append(result);
    }
  });
  chapters.querySelector('p').hidden = links.some(link => !link.hidden);
  chapters.scrollTop = 0;
});
search.addEventListener('keydown', event => {
  if (event.key === 'Enter' && !event.isComposing) links.find(link => !link.hidden)?.click();
});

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
