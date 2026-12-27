(() => {
    const tabs = document.querySelector(".tabs");
    const bar = tabs.parentElement;
    const list = bar.closest(".list-scroll");
    const heading = list.querySelector(".page-head");
    const find = bar.querySelector(".find-anime");

    function positionFind() {
        const head = heading.getBoundingClientRect();
        const row = bar.getBoundingClientRect();
        const center = head.top + head.height / 2;
        const pinned = list.getBoundingClientRect().top + tabs.getBoundingClientRect().height / 2 - 1.5;
        bar.toggleAttribute("data-compact", center <= pinned);
        // Follow the heading until the button reaches the center of the sticky tab text.
        find.style.top = Math.max(center, pinned) - row.top + "px";
    }

    list.addEventListener("scroll", positionFind, { passive: true });
    const layout = new ResizeObserver(positionFind);
    layout.observe(heading);
    layout.observe(bar);
    layout.observe(list);
    positionFind();

    function positionUnderline() {
        const active = tabs.querySelector(".tab.active");
        if (!active) return;

        // Both offsets and the underline use the scrolling tab bar as their origin.
        tabs.style.setProperty("--tab-left", active.offsetLeft + "px");
        tabs.style.setProperty("--tab-width", active.offsetWidth + "px");
        tabs.dataset.ready = "";
    }

    positionUnderline();
    new MutationObserver(() => {
        positionUnderline();
        const active = tabs.querySelector(".tab.active");
        if (!active) return;
        // Reveal the destination on narrow windows without scrolling the list.
        const right = active.offsetLeft + active.offsetWidth;
        if (active.offsetLeft < tabs.scrollLeft) tabs.scrollLeft = active.offsetLeft;
        else if (right > tabs.scrollLeft + tabs.clientWidth) tabs.scrollLeft = right - tabs.clientWidth;
    }).observe(tabs, {
        attributes: true, attributeFilter: ["class"], subtree: true
    });
    const resize = new ResizeObserver(positionUnderline);
    resize.observe(tabs);
    tabs.querySelectorAll(".tab").forEach(tab => resize.observe(tab));
})();
