(function () {
  const sidebar = document.querySelector(".sidebar");
  const content = document.querySelector(".content");
  const search = document.querySelector(".search");
  const menu = document.querySelector(".menu");
  let sections = [];
  let order = [];
  const languages = {
    lua: "luau",
    luau: "luau",
    rust: "rust",
    rs: "rust",
    wgsl: "rust",
    wesl: "rust",
    json: "json",
    bash: "bash",
    sh: "bash",
    shell: "bash",
    toml: "ini",
    python: "python",
  };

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
          "game workspace script task plugin require print warn error assert pcall xpcall select tostring tonumber ipairs pairs next setmetatable getmetatable rawget rawset rawequal unpack table string math coroutine os buffer utf8 bit32 debug Instance Vector3 Vector2 CFrame Color3 UDim UDim2 Rect Ray Enum TweenInfo ColorSequence ColorSequenceKeypoint NumberSequence NumberSequenceKeypoint RaycastParams OverlapParams",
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
      ],
    }));
  }

  function addCopyButtons() {
    for (const pre of content.querySelectorAll("pre")) {
      if (pre.querySelector(".copy")) {
        continue;
      }
      const button = document.createElement("button");
      button.type = "button";
      button.className = "copy";
      button.textContent = "Copy";
      button.addEventListener("click", async () => {
        const code = pre.querySelector("code");
        try {
          await navigator.clipboard.writeText((code || pre).textContent);
          button.textContent = "Copied";
        } catch (error) {
          button.textContent = "Select and copy";
        }
        setTimeout(() => {
          button.textContent = "Copy";
        }, 1400);
      });
      pre.appendChild(button);
    }
  }

  function highlight() {
    addCopyButtons();
    if (!window.hljs) {
      return;
    }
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

  function renderNav(filter) {
    const needle = (filter || "").toLowerCase();
    const current = parseRoute().page;
    sidebar.innerHTML = "";
    for (const section of sections) {
      const pages = section.pages.filter((page) => !needle || page.title.toLowerCase().includes(needle));
      if (pages.length === 0) {
        continue;
      }
      const heading = document.createElement("h2");
      heading.textContent = section.title;
      sidebar.appendChild(heading);
      for (const page of pages) {
        const link = document.createElement("a");
        link.href = "#/" + page.path;
        link.textContent = page.title;
        if (page.path === current) {
          link.className = "current";
        }
        sidebar.appendChild(link);
      }
    }
  }

  function pager(current) {
    const index = order.findIndex((page) => page.path === current);
    if (index < 0) {
      return "";
    }
    const previous = order[index - 1];
    const next = order[index + 1];
    const left = previous ? `<a href="#/${previous.path}">← ${previous.title}</a>` : "<span></span>";
    const right = next ? `<a href="#/${next.path}">${next.title} →</a>` : "<span></span>";
    return `<nav class="pager">${left}${right}</nav>`;
  }

  async function show() {
    const route = parseRoute();
    renderNav(search.value);
    setMenu(false);
    let text;
    try {
      const response = await fetch(`pages/${route.page}.md`, { cache: "no-cache" });
      if (!response.ok) {
        throw new Error(response.status);
      }
      text = await response.text();
    } catch (error) {
      content.innerHTML = `<h1>Page not found</h1><p class="status">There is no page called <code>${route.page}</code>.</p>`;
      return;
    }
    content.innerHTML = marked.parse(text) + pager(route.page);
    highlight();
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
    const title = content.querySelector("h1");
    document.title = title ? `${title.textContent} · Shade` : "Shade Documentation";
    const anchor = route.anchor && document.getElementById(route.anchor);
    if (anchor) {
      anchor.scrollIntoView();
    } else {
      window.scrollTo(0, 0);
      content.focus({ preventScroll: true });
    }
  }

  async function start() {
    registerLuau();
    try {
      const response = await fetch("pages/nav.json", { cache: "no-cache" });
      sections = await response.json();
    } catch (error) {
      sections = [];
    }
    order = sections.flatMap((section) => section.pages);
    search.addEventListener("input", () => renderNav(search.value));
    menu.setAttribute("aria-expanded", "false");
    menu.addEventListener("click", (event) => {
      event.stopPropagation();
      setMenu(!sidebar.classList.contains("open"));
    });
    document.addEventListener("click", (event) => {
      if (sidebar.classList.contains("open") && !sidebar.contains(event.target)) {
        setMenu(false);
      }
    });
    document.addEventListener("keydown", (event) => {
      if (event.key === "Escape") {
        setMenu(false);
      }
    });
    window.addEventListener("hashchange", show);
    await show();
  }

  function setMenu(open) {
    sidebar.classList.toggle("open", open);
    menu.setAttribute("aria-expanded", String(open));
  }

  start();
})();
