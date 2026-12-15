// Review candidates, not automatic permission to remove navigation or change controls.
function review({ pairs, switches }) {
  const normalize = (text) =>
    text.normalize('NFC').trim().replace(/\s+/gu, ' ');
  const findings = [];
  pairs.forEach(([destination, title], index) => {
    if (normalize(destination) && normalize(destination) === normalize(title))
      findings.push({ code: 'repeated-destination', index });
  });
  switches.forEach(({ hasLabel }, index) => {
    if (!hasLabel) findings.push({ code: 'switch-context-not-visible', index });
  });
  return findings;
}

// Run in the rendered document. Only stable finding codes/ordinals go into reports.
function collectSemantics() {
  function visible(node) {
    if (
      !node ||
      !node.checkVisibility({ opacityProperty: true, visibilityProperty: true })
    )
      return false;
    const r = node.getBoundingClientRect(),
      style = getComputedStyle(node);
    return (
      r.width > 0 &&
      r.height > 0 &&
      r.bottom > 0 &&
      r.top < innerHeight &&
      r.right > 0 &&
      r.left < innerWidth &&
      style.clip === 'auto' &&
      style.clipPath === 'none'
    );
  }
  const pairs = [];
  const headings = 'h1,h2,h3,h4,h5,h6,[role="heading"]';
  for (const nav of document.querySelectorAll(
    '.ant-breadcrumb,nav[aria-label*="breadcrumb" i]'
  )) {
    if (!visible(nav)) continue;
    const last =
      nav.querySelector('[aria-current="page"]') ||
      [...nav.querySelectorAll('li:not(.ant-breadcrumb-separator)')]
        .filter(visible)
        .at(-1);
    const next = nav.nextElementSibling;
    const heading = next?.matches(headings)
      ? next
      : next?.querySelector(headings);
    if (visible(last) && visible(heading))
      pairs.push([last.innerText, heading.innerText]);
  }
  const switches = [...document.querySelectorAll('[role="switch"]')]
    .filter(visible)
    .map((node) => {
      const ids = (node.getAttribute('aria-labelledby') || '')
        .split(/\s+/)
        .filter(Boolean);
      const candidates = [
        ...(node.labels || []),
        ...ids.map((id) => document.getElementById(id)),
        node.previousElementSibling,
        node.nextElementSibling
      ];
      const hasLabel = candidates.some(
        (el) =>
          visible(el) &&
          !el.matches('button,input,a,[role="switch"],[role="button"]') &&
          el.innerText?.trim()
      );
      return { hasLabel };
    });
  return { pairs, switches };
}
module.exports = { review, collectSemantics };
