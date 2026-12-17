(() => {
    const tabs = document.querySelector(".tabs");
    function positionUnderline() {
        const active = tabs.querySelector(".tab.active");
        if (!active) return;

        // Both offsets and the underline use the scrolling tab bar as their origin.
        tabs.style.setProperty("--tab-left", active.offsetLeft + "px");
        tabs.style.setProperty("--tab-width", active.offsetWidth + "px");
        tabs.dataset.ready = "";
    }

    positionUnderline();
    new MutationObserver(positionUnderline).observe(tabs, {
        attributes: true, attributeFilter: ["class"], subtree: true
    });
    const resize = new ResizeObserver(positionUnderline);
    resize.observe(tabs);
    tabs.querySelectorAll(".tab").forEach(tab => resize.observe(tab));
})();
