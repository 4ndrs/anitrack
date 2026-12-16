// One set of listeners for the whole grid, including newly loaded cards.
(() => {
    const gap = 12;
    function place(card) {
        const preview = card.querySelector('.preview');
        const anchor = card.getBoundingClientRect();
        const { width, height } = preview.getBoundingClientRect();
        if (!width) return;

        const viewport = document.documentElement;
        const headerBottom = document.querySelector('.header')?.getBoundingClientRect().bottom ?? 0;
        const right = anchor.right + gap;
        const left = anchor.left - gap - width;
        const x = right + width + gap <= viewport.clientWidth ? right : left;
        const y = anchor.top + anchor.height * 0.03;
        preview.style.left = Math.max(gap, x) + 'px';
        preview.style.top = Math.max(headerBottom + gap, Math.min(y, viewport.clientHeight - height - gap)) + 'px';
        preview.style.visibility = anchor.bottom > headerBottom && anchor.top < viewport.clientHeight
            ? 'visible' : 'hidden';
    }

    function enter(event) {
        const card = event.target.closest('.card');
        if (card && (event.type === 'focusin' || !card.contains(event.relatedTarget))) place(card);
    }
    function reposition() {
        document.querySelectorAll('.card:hover, .card:focus').forEach(place);
    }
    document.addEventListener('mouseover', enter);
    document.addEventListener('focusin', enter);
    // Element scroll events do not bubble. Listen only for the list, not dialog scrolls.
    document.addEventListener('scroll', event => {
        if (event.target.classList?.contains('list-scroll')) reposition();
    }, true);
    window.addEventListener('resize', reposition);
})();
