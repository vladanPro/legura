const types = new Map([
  ["heading", { label: "Heading", tag: "h3", limit: 160 }],
  ["text", { label: "Text", tag: "p", limit: 2000 }],
]);
const maxBlocks = 20;

const editor = document.querySelector('[data-bricktory="editor"]');
if (editor) mount(editor);

function mount(root) {
  const picker = root.querySelector('[data-bricktory="picker"]');
  const list = root.querySelector('[data-bricktory="blocks"]');
  const preview = root.querySelector('[data-bricktory="preview"]');
  const status = root.querySelector('[data-bricktory="status"]');
  const empty = preview.firstElementChild;
  const addButtons = [...picker.querySelectorAll("[data-bricktory-add]")];
  const blocks = [];
  let nextId = 0;

  function syncOrder() {
    empty.hidden = blocks.length > 0;
    for (const button of addButtons) button.disabled = blocks.length >= maxBlocks;
    blocks.forEach(({ label, field, up, down }, index) => {
      field.textContent = `${label} ${index + 1}`;
      up.disabled = index === 0;
      down.disabled = index === blocks.length - 1;
    });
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

  function add(kind) {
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
    field.htmlFor = input.id;
    actions.className = "legura-bricktory__options";
    const block = { row, field, input, output, label: type.label };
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
    }
    input.addEventListener("input", update);
    update();
    actions.append(block.up, block.down, remove);
    row.append(field, input, actions);
    blocks.push(block);
    list.append(row);
    preview.append(output);
    picker.open = false;
    syncOrder();
    input.focus();
    status.textContent = `${type.label} block added.`;
  }

  for (const button of addButtons) {
    button.addEventListener("click", () => add(button.dataset.bricktoryAdd));
  }
  root.hidden = false;
}
