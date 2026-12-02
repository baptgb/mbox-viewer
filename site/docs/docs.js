// Documentation pages: opens and closes the sidebar under 900 px wide (the menu button) and, on
// wider screens, scrolls the sidebar so the current page link is visible.
// Copied to site/docs/docs.js by scripts/build-docs.cjs.
(function () {
  var button = document.querySelector(".doc-menu-btn");
  var sidebar = document.getElementById("doc-sidebar");
  if (!button || !sidebar) return;

  // On desktop the sticky sidebar scrolls on its own: bring the current page link into view.
  var cur = sidebar.querySelector('a[aria-current="page"]');
  if (cur && window.matchMedia("(min-width: 900px)").matches) {
    var offset = cur.getBoundingClientRect().top - sidebar.getBoundingClientRect().top + sidebar.scrollTop;
    sidebar.scrollTop = Math.max(0, offset - sidebar.clientHeight / 3);
  }

  function setOpen(open) {
    button.setAttribute("aria-expanded", open ? "true" : "false");
    sidebar.classList.toggle("is-open", open);
  }

  button.addEventListener("click", function () {
    setOpen(button.getAttribute("aria-expanded") !== "true");
  });

  document.addEventListener("keydown", function (e) {
    if (e.key === "Escape" && button.getAttribute("aria-expanded") === "true") {
      setOpen(false);
      button.focus();
    }
  });
})();
