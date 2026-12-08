(function () {
  const body = document.body;
  const tree = document.querySelector(".tree");
  const sidebarHead = document.querySelector(".sidebar-head");
  const content = document.querySelector(".content");
  const search = document.querySelector(".search");
  const menu = document.querySelector(".menu");
  const find = document.querySelector(".find");
  const collapse = document.querySelector(".collapse");
  const crumbs = document.querySelector(".crumbs");
  const scrim = document.querySelector(".scrim");
  const mobile = window.matchMedia("(max-width: 820px)");
  const repository = "https://github.com/thekingofspace/Shade";
  const copyIcon = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3"/></svg>';
  const doneIcon = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="m5 12.5 4.5 4.5L19 7.5"/></svg>';
  const editIcon = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 20h4L19 9l-4-4L4 16zm9.5-13.5 4 4"/></svg>';
  let sections = [];
  let scopes = {};
  const scopeHints = {
    Shared: "Available to game scripts and server scripts",
    Game: "Only available to game (client) scripts",
    Server: "Only available to server scripts",
    Studio: "Only available to Studio plugins",
  };
  const languages = {
    lua: "luau",
    luau: "luau",
    rust: "rust",
    rs: "rust",
    wgsl: "rust",
    "wgsl-error": "rust",
    wesl: "rust",
    json: "json",
    bash: "bash",
    sh: "bash",
    shell: "bash",
    toml: "ini",
    python: "python",
  };

  function remember(key, value) {
    try {
      if (value === null) {
        localStorage.removeItem(key);
      } else {
        localStorage.setItem(key, value);
      }
    } catch (error) {
      return;
    }
  }

  function recall(key) {
    try {
      return localStorage.getItem(key);
    } catch (error) {
      return null;
    }
  }

  function registerLuau() {
    if (!window.hljs) {
      return;
    }
    const calls = /\b(?!(?:and|or|not|if|elseif|while|until|return|function|then|do|in|local|type|typeof)\b)[A-Za-z_]\w*(?=\s*\()/;
    hljs.registerLanguage("luau", (hljs) => ({
      name: "Luau",
      keywords: {
        keyword: "and break continue do else elseif end export for function if in local not or repeat return then type typeof until while",
        literal: "true false nil self",
        built_in:
          "game workspace script task plugin require print warn error assert pcall xpcall select tostring tonumber ipairs pairs next setmetatable getmetatable rawget rawset rawequal unpack table string math coroutine os buffer utf8 bit32 debug Enum",
      },
      contains: [
        hljs.COMMENT(/--\[=*\[/, /\]=*\]/),
        hljs.COMMENT("--", "$"),
        { scope: "string", begin: /\[=*\[/, end: /\]=*\]/ },
        hljs.QUOTE_STRING_MODE,
        hljs.APOS_STRING_MODE,
        { scope: "string", begin: "`", end: "`", contains: [hljs.BACKSLASH_ESCAPE, { scope: "subst", begin: /\{/, end: /\}/ }] },
        { scope: "number", begin: /\b(?:0[xX][\da-fA-F_]+|0[bB][01_]+|\d[\d_]*(?:\.[\d_]+)?(?:[eE][+-]?\d+)?)\b/ },
        { begin: /\.[A-Za-z_]\w*\b(?!\s*\()/ },
        { scope: "title.function", begin: calls },
        { scope: "type", begin: /(?<=[:>]\s*)[A-Z]\w*/ },
        { scope: "operator", begin: /\.\.\.?|[=~<>]=|[-+*/%^#=<>]|\/\// },
      ],
    }));
  }

  function lineCount(text) {
    return text.replace(/\n$/, "").split("\n").length;
  }

  function decorateCode() {
    for (const pre of content.querySelectorAll("pre")) {
      if (pre.parentElement.classList.contains("code")) {
        continue;
      }
      const code = pre.querySelector("code") || pre;
      const wrapper = document.createElement("div");
      wrapper.className = "code";
      pre.replaceWith(wrapper);
      wrapper.appendChild(pre);
      const gutter = document.createElement("span");
      gutter.className = "gutter";
      gutter.setAttribute("aria-hidden", "true");
      gutter.textContent = Array.from({ length: lineCount(code.textContent) }, (_, index) => index + 1).join("\n");
      pre.insertBefore(gutter, pre.firstChild);
      const button = document.createElement("button");
      button.type = "button";
      button.className = "copy";
      button.setAttribute("aria-label", "Copy code");
      button.title = "Copy";
      button.innerHTML = copyIcon;
      button.addEventListener("click", async () => {
        try {
          await navigator.clipboard.writeText(code.textContent);
          button.innerHTML = doneIcon;
          button.title = "Copied";
        } catch (error) {
          button.title = "Select the code to copy it";
        }
        setTimeout(() => {
          button.innerHTML = copyIcon;
          button.title = "Copy";
        }, 1400);
      });
      wrapper.appendChild(button);
    }
  }

  function decorateTables() {
    for (const table of content.querySelectorAll("table")) {
      if (table.parentElement.classList.contains("table-wrap")) {
        continue;
      }
      const wrapper = document.createElement("div");
      wrapper.className = "table-wrap";
      table.replaceWith(wrapper);
      wrapper.appendChild(table);
    }
  }

  function highlight() {
    if (window.hljs) {
      for (const block of content.querySelectorAll("pre code")) {
        const match = /language-([\w+-]+)/.exec(block.className);
        const language = match && languages[match[1].toLowerCase()];
        if (!language || !hljs.getLanguage(language)) {
          continue;
        }
        block.innerHTML = hljs.highlight(block.textContent, { language, ignoreIllegals: true }).value;
        block.classList.add("hljs");
      }
    }
    decorateCode();
    decorateTables();
  }

  function slug(text) {
    return text
      .toLowerCase()
      .trim()
      .replace(/<[^>]+>/g, "")
      .replace(/[^a-z0-9 _-]/g, "")
      .replace(/[\s_]+/g, "-")
      .replace(/-+/g, "-");
  }

  function parseRoute() {
    const raw = decodeURIComponent(location.hash.replace(/^#\/?/, ""));
    const [page, anchor] = raw.split("#");
    return { page: page || "index", anchor: anchor || "" };
  }

  function pageFromLink(href, current) {
    if (!href || /^[a-z]+:/i.test(href) || href.startsWith("#")) {
      return null;
    }
    const [path, anchor] = href.split("#");
    if (!path.endsWith(".md")) {
      return null;
    }
    const base = current.includes("/") ? current.slice(0, current.lastIndexOf("/") + 1) : "";
    const parts = (path.startsWith("/") ? path.slice(1) : base + path).split("/");
    const resolved = [];
    for (const part of parts) {
      if (part === "..") {
        resolved.pop();
      } else if (part !== "." && part !== "") {
        resolved.push(part);
      }
    }
    return { page: resolved.join("/").replace(/\.md$/, ""), anchor: anchor || "" };
  }

  function area(page) {
    if (page === "index") {
      return "home";
    }
    return page.startsWith("api/") ? "api" : "guides";
  }

  const chevron = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="m9 6 6 6-6 6"/></svg>';

  function allPages(section) {
    return section.pages.concat(...(section.groups || []).map((group) => group.pages));
  }

  function sectionArea(section) {
    const pages = allPages(section);
    return pages.length > 0 && pages.every((page) => page.path.startsWith("api/")) ? "api" : "guides";
  }

  function openGroups() {
    try {
      return new Set(JSON.parse(recall("shade-docs-open-groups") || "[]"));
    } catch (error) {
      return new Set();
    }
  }

  function toggleGroup(key) {
    const open = openGroups();
    if (open.has(key)) {
      open.delete(key);
    } else {
      open.add(key);
    }
    remember("shade-docs-open-groups", JSON.stringify([...open]));
  }

  function pageLink(page, current) {
    const link = document.createElement("a");
    link.href = "#/" + page.path;
    link.textContent = page.title;
    if (page.path === current) {
      link.className = "current";
      link.setAttribute("aria-current", "page");
    }
    return link;
  }

  function navArea(page) {
    return area(page) === "api" ? "api" : "guides";
  }

  function areaSections(page) {
    const wanted = navArea(page);
    return sections.filter((section) => sectionArea(section) === wanted);
  }

  function locate(page) {
    for (const section of sections) {
      const entry = section.pages.find((candidate) => candidate.path === page);
      if (entry) {
        return { section, entry };
      }
      for (const group of section.groups || []) {
        const grouped = group.pages.find((candidate) => candidate.path === page);
        if (grouped) {
          return { section, entry: grouped, group };
        }
      }
    }
    return null;
  }

  function renderNav(filter) {
    const needle = (filter || "").toLowerCase().trim();
    const current = parseRoute().page;
    sidebarHead.textContent = needle ? "Search results" : navArea(current) === "api" ? "API reference" : "Guides";
    tree.innerHTML = "";
    let shown = 0;
    const open = openGroups();
    for (const section of needle ? sections : areaSections(current)) {
      const matches = (page, extra) => !needle || page.title.toLowerCase().includes(needle) || section.title.toLowerCase().includes(needle) || (extra || "").toLowerCase().includes(needle);
      const pages = section.pages.filter((page) => matches(page));
      const groups = (section.groups || [])
        .map((group) => ({ group, pages: group.pages.filter((page) => matches(page, group.title)) }))
        .filter((entry) => entry.pages.length > 0);
      if (pages.length === 0 && groups.length === 0) {
        continue;
      }
      const heading = document.createElement("h2");
      heading.textContent = section.title;
      tree.appendChild(heading);
      for (const page of pages) {
        tree.appendChild(pageLink(page, current));
        shown += 1;
      }
      for (const { group, pages: groupPages } of groups) {
        const key = `${section.title}/${group.title}`;
        const expanded = Boolean(needle) || open.has(key) || groupPages.some((page) => page.path === current);
        const button = document.createElement("button");
        button.type = "button";
        button.className = "tree-group";
        button.setAttribute("aria-expanded", String(expanded));
        button.innerHTML = `<span>${group.title}</span><span class="count">${groupPages.length}</span>${chevron}`;
        const list = document.createElement("div");
        list.className = "tree-group-pages";
        list.hidden = !expanded;
        for (const page of groupPages) {
          list.appendChild(pageLink(page, current));
          shown += 1;
        }
        button.addEventListener("click", () => {
          const now = list.hidden;
          list.hidden = !now;
          button.setAttribute("aria-expanded", String(now));
          if (!needle) {
            toggleGroup(key);
          }
        });
        tree.appendChild(button);
        tree.appendChild(list);
      }
    }
    if (shown === 0) {
      const empty = document.createElement("p");
      empty.className = "empty";
      empty.textContent = "No pages match.";
      tree.appendChild(empty);
    }
  }

  function renderRail(page) {
    const current = area(page);
    for (const link of document.querySelectorAll(".rail-link[data-area]")) {
      link.classList.toggle("current", link.dataset.area === current);
    }
  }

  function renderCrumbs(page, title) {
    const found = locate(page);
    const parts = [];
    const areaNames = { home: "Home", guides: "Guides", api: "API" };
    const areaLinks = { home: "#/index", guides: "#/getting-started", api: "#/api/globals" };
    const current = area(page);
    crumbs.innerHTML = "";
    const add = (text, href, className) => {
      if (parts.length > 0) {
        const sep = document.createElement("span");
        sep.className = "sep";
        sep.textContent = "/";
        crumbs.appendChild(sep);
      }
      const element = document.createElement(href ? "a" : "span");
      if (href) {
        element.href = href;
      }
      element.className = className;
      element.textContent = text;
      crumbs.appendChild(element);
      parts.push(element);
    };
    if (current !== "home") {
      add(areaNames[current], areaLinks[current], "area");
    }
    if (found && current !== "home" && found.section.title !== areaNames[current]) {
      add(found.section.title, "#/" + allPages(found.section)[0].path, "area");
    }
    if (found && found.group) {
      add(found.group.title, null, "area");
    }
    add(found ? found.entry.title : title || page, null, "here");
  }

  function pager(current) {
    const order = areaSections(current).flatMap(allPages);
    const index = order.findIndex((page) => page.path === current);
    if (index < 0) {
      return "";
    }
    const previous = order[index - 1];
    const next = order[index + 1];
    const left = previous ? `<a class="previous" href="#/${previous.path}"><span>Previous</span>${previous.title}</a>` : "";
    const right = next ? `<a class="next" href="#/${next.path}"><span>Next</span>${next.title}</a>` : "";
    return `<nav class="pager">${left}${right}</nav>`;
  }

  function pageHead(page) {
    const title = content.querySelector("h1");
    if (!title) {
      return;
    }
    const head = document.createElement("div");
    head.className = "page-head";
    title.replaceWith(head);
    const heading = document.createElement("div");
    heading.className = "page-title";
    heading.appendChild(title);
    head.appendChild(heading);
    const service = page.startsWith("api/services/") ? page.slice("api/services/".length) : null;
    const scope = service && scopes[service];
    if (scope) {
      const pill = document.createElement("span");
      pill.className = `scope-pill scope-${scope.toLowerCase()}`;
      pill.textContent = scope;
      pill.title = scopeHints[scope] || scope;
      heading.appendChild(pill);
    }
    const actions = document.createElement("div");
    actions.className = "page-actions";
    const edit = document.createElement("a");
    edit.href = `${repository}/edit/master/docs/pages/${page}.md`;
    edit.rel = "noopener";
    edit.innerHTML = `${editIcon}<span>Edit</span>`;
    actions.appendChild(edit);
    head.appendChild(actions);
  }

  async function show() {
    const route = parseRoute();
    renderNav(search.value);
    renderRail(route.page);
    setOpen(false);
    let text;
    try {
      const response = await fetch(`pages/${route.page}.md`, { cache: "no-cache" });
      if (!response.ok) {
        throw new Error(response.status);
      }
      text = await response.text();
    } catch (error) {
      renderCrumbs(route.page, "Not found");
      content.innerHTML = `<h1>Page not found</h1><p class="status">There is no page called <code>${route.page.replace(/[<>&"]/g, "")}</code>.</p>`;
      return;
    }
    content.innerHTML = marked.parse(text) + pager(route.page);
    const used = new Map();
    for (const heading of content.querySelectorAll("h1, h2, h3, h4")) {
      let id = slug(heading.textContent);
      const count = used.get(id) || 0;
      used.set(id, count + 1);
      if (count > 0) {
        id = `${id}-${count}`;
      }
      heading.id = id;
    }
    for (const link of content.querySelectorAll("a[href]")) {
      const target = pageFromLink(link.getAttribute("href"), route.page);
      if (target) {
        link.setAttribute("href", "#/" + target.page + (target.anchor ? "#" + target.anchor : ""));
      } else if (link.getAttribute("href").startsWith("#") && !link.getAttribute("href").startsWith("#/")) {
        link.setAttribute("href", "#/" + route.page + link.getAttribute("href"));
      } else if (/^https?:/i.test(link.getAttribute("href"))) {
        link.setAttribute("rel", "noopener");
      }
    }
    highlight();
    const title = content.querySelector("h1");
    renderCrumbs(route.page, title && title.textContent);
    pageHead(route.page);
    document.title = title && route.page !== "index" ? `${title.textContent} · Shade` : "Shade Documentation";
    const anchor = route.anchor && document.getElementById(route.anchor);
    if (anchor) {
      anchor.scrollIntoView();
    } else {
      window.scrollTo(0, 0);
      content.focus({ preventScroll: true });
    }
  }

  function setOpen(open) {
    body.classList.toggle("open", open);
    menu.setAttribute("aria-expanded", String(mobile.matches ? open : !body.classList.contains("collapsed")));
  }

  function setCollapsed(collapsed) {
    body.classList.toggle("collapsed", collapsed);
    collapse.querySelector("span").textContent = collapsed ? "Show sidebar" : "Hide sidebar";
    remember("shade-docs-collapsed", collapsed ? "1" : null);
    menu.setAttribute("aria-expanded", String(!collapsed));
  }

  async function start() {
    registerLuau();
    setCollapsed(recall("shade-docs-collapsed") === "1");
    try {
      const response = await fetch("pages/nav.json", { cache: "no-cache" });
      sections = await response.json();
    } catch (error) {
      sections = [];
    }
    try {
      const response = await fetch("pages/scopes.json", { cache: "no-cache" });
      scopes = await response.json();
    } catch (error) {
      scopes = {};
    }
    search.addEventListener("input", () => renderNav(search.value));
    search.addEventListener("keydown", (event) => {
      if (event.key === "Enter") {
        const first = tree.querySelector("a");
        if (first) {
          location.hash = first.getAttribute("href");
        }
      }
    });
    menu.addEventListener("click", (event) => {
      event.stopPropagation();
      if (mobile.matches) {
        setOpen(!body.classList.contains("open"));
      } else {
        setCollapsed(!body.classList.contains("collapsed"));
      }
    });
    collapse.addEventListener("click", () => setCollapsed(!body.classList.contains("collapsed")));
    find.addEventListener("click", (event) => {
      event.stopPropagation();
      if (mobile.matches) {
        setOpen(true);
      } else if (body.classList.contains("collapsed")) {
        setCollapsed(false);
      }
      search.focus();
    });
    scrim.addEventListener("click", () => setOpen(false));
    document.addEventListener("keydown", (event) => {
      if (event.key === "Escape") {
        setOpen(false);
      } else if (event.key === "/" && document.activeElement !== search && !/input|textarea/i.test(document.activeElement.tagName)) {
        event.preventDefault();
        find.click();
      }
    });
    mobile.addEventListener("change", () => setOpen(false));
    window.addEventListener("hashchange", show);
    await show();
  }

  start();
})();
