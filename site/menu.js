const menu = document.querySelector('.menu');
const nav = document.querySelector('#nav');
const header = document.querySelector('header');
const compactHeader = window.matchMedia('(max-width: 920px)');
menu.hidden = false;

function setMenu(open) {
  menu.setAttribute('aria-expanded', String(open));
  if (open) nav.querySelector('a').focus();
}

menu.addEventListener('click', () => setMenu(menu.getAttribute('aria-expanded') !== 'true'));
compactHeader.addEventListener('change', () => {
  const inNav = nav.contains(document.activeElement);
  const onMenu = document.activeElement === menu;
  setMenu(false);
  if (compactHeader.matches && inNav) menu.focus();
  if (!compactHeader.matches && onMenu) nav.querySelector('a').focus();
});
document.addEventListener('click', event => {
  if (!menu.contains(event.target)) setMenu(false);
});
header.addEventListener('keydown', event => {
  if (event.key === 'Escape' && menu.getAttribute('aria-expanded') === 'true') {
    setMenu(false);
    menu.focus();
  }
});
header.addEventListener('focusout', event => {
  const next = event.relatedTarget;
  if (next && next !== menu && !nav.contains(next)) setMenu(false);
});
