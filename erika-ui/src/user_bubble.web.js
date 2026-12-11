export function mount({ props, actions, effect }) {
  const row = document.createElement("div");
  row.style.cssText = "display:flex;justify-content:flex-end;padding-inline-start:28px";
  const bubble = document.createElement("div");
  bubble.style.cssText = "padding:9px 14px;border-radius:16px;background:var(--bern-glass-bg,rgba(145,145,145,.18));border:1px solid var(--bern-glass-border,rgba(145,145,145,.24));backdrop-filter:blur(14px);-webkit-backdrop-filter:blur(14px);white-space:pre-wrap;overflow-wrap:anywhere;user-select:text";
  bubble.ondblclick = () => actions.reuse();
  effect(() => {
    bubble.textContent = props.message();
    bubble.title = props.reuseLabel();
  });
  row.append(bubble);
  return row;
}
