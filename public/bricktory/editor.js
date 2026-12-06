const types = new Map([
  ["heading", { label: "Heading", tag: "h3", limit: 160 }],
  ["text", { label: "Text", tag: "p", limit: 2000 }],
]);
const maxBlocks = 20;
const maxBytes = 12_000;

const editor = document.querySelector('[data-bricktory="editor"]');
if (editor) mount(editor);

function mount(root) {
  const picker = root.querySelector('[data-bricktory="picker"]');
  const list = root.querySelector('[data-bricktory="blocks"]');
  const preview = root.querySelector('[data-bricktory="preview"]');
  const status = root.querySelector('[data-bricktory="status"]');
  const empty = preview.firstElementChild;
  const addButtons = [...picker.querySelectorAll("[data-bricktory-add]")];
  const form = root.querySelector('[data-bricktory="save"]');
  const documentField = form?.elements.namedItem("document");
  const save = form?.querySelector('button[type="submit"]');
  const limit = form?.querySelector('[data-bricktory="limit"]');
  const publish = document.querySelector('[data-bricktory="publish"]');
  const publishButton = publish?.querySelector('button[type="submit"]');
  const publishHint = publish?.querySelector('[data-bricktory="publish-hint"]');
  const blocks = [];
  let nextId = 0;
  let savedDocument;

  function syncDocument() {
    if (!documentField) return;
    documentField.value = JSON.stringify({
      version: 1,
      blocks: blocks.map(({ kind, input }) => ({ kind, text: input.value })),
    });
    save.disabled = new TextEncoder().encode(documentField.value).length > maxBytes;
    limit.hidden = !save.disabled;
    if (publishButton && savedDocument !== undefined) {
      publishButton.disabled = documentField.value !== savedDocument;
      publishHint.hidden = !publishButton.disabled;
    }
  }

  function syncOrder() {
    empty.hidden = blocks.length > 0;
    for (const button of addButtons) button.disabled = blocks.length >= maxBlocks;
    blocks.forEach(({ label, field, up, down }, index) => {
      field.textContent = `${label} ${index + 1}`;
      up.disabled = index === 0;
      down.disabled = index === blocks.length - 1;
    });
    syncDocument();
  }

  function move(block, delta) {
    const from = blocks.indexOf(block);
    const to = from + delta;
    if (from < 0 || to < 0 || to >= blocks.length) return;
    const neighbor = blocks[to];
    blocks.splice(from, 1);
    blocks.splice(to, 0, block);
    if (delta < 0) {
      neighbor.row.before(block.row);
      neighbor.output.before(block.output);
    } else {
      neighbor.row.after(block.row);
      neighbor.output.after(block.output);
    }
    syncOrder();
    block.input.focus();
    status.textContent = `Block moved to position ${to + 1}.`;
  }

  function add(kind, value = "", focus = true) {
    const type = types.get(kind);
    if (!type || blocks.length >= maxBlocks) return;
    const row = document.createElement("li");
    const field = document.createElement("label");
    const input = document.createElement(kind === "heading" ? "input" : "textarea");
    const actions = document.createElement("div");
    const output = document.createElement(type.tag);
    input.id = `bricktory-block-${++nextId}`;
    input.className = kind === "heading" ? "ax-input" : "ax-textarea";
    input.maxLength = type.limit;
    input.value = value;
    field.htmlFor = input.id;
    actions.className = "legura-bricktory__options";
    const block = { kind, row, field, input, output, label: type.label };
    const button = (label, handler) => {
      const control = document.createElement("button");
      control.type = "button";
      control.className = "ax-button";
      control.dataset.variant = "secondary";
      control.textContent = label;
      control.addEventListener("click", handler);
      return control;
    };
    block.up = button("Move up", () => move(block, -1));
    block.down = button("Move down", () => move(block, 1));
    const remove = button("Remove", () => {
      const index = blocks.indexOf(block);
      blocks.splice(index, 1);
      row.remove();
      output.remove();
      syncOrder();
      (blocks[index]?.input ?? blocks[index - 1]?.input ?? picker.querySelector("summary")).focus();
      status.textContent = `${type.label} block removed.`;
    });
    function update() {
      output.textContent = input.value.trim() || type.label;
      syncDocument();
    }
    input.addEventListener("input", update);
    update();
    actions.append(block.up, block.down, remove);
    row.append(field, input, actions);
    blocks.push(block);
    list.append(row);
    preview.append(output);
    syncOrder();
    if (focus) {
      picker.open = false;
      input.focus();
      status.textContent = `${type.label} block added.`;
    }
  }

  for (const button of addButtons) {
    button.addEventListener("click", () => add(button.dataset.bricktoryAdd));
  }
  if (documentField?.value) {
    try {
      const draft = JSON.parse(documentField.value);
      if (draft.version !== 1 || !Array.isArray(draft.blocks) || draft.blocks.length > maxBlocks ||
          !draft.blocks.every(({ kind, text }) => types.has(kind) && typeof text === "string" && text.length <= types.get(kind).limit)) {
        throw new Error("Invalid block document");
      }
      for (const { kind, text } of draft.blocks) add(kind, text, false);
    } catch {
      status.textContent = "This draft could not be loaded. Saving is disabled.";
      picker.hidden = true;
      if (publishButton) publishButton.disabled = true;
      root.hidden = false;
      return;
    }
  }
  syncDocument();
  savedDocument = documentField?.value;
  if (form) {
    form.addEventListener("submit", (event) => {
      syncDocument();
      if (save.disabled) event.preventDefault();
    });
  }
  root.hidden = false;
}
