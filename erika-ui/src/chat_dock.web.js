export function mount({ props, actions, effect }) {
  const root = document.createElement("div");
  root.style.cssText = "display:grid;gap:8px;width:100%;box-sizing:border-box;color:var(--bern-text-primary, CanvasText);accent-color:currentColor;caret-color:currentColor";
  const card = () => {
    const box = document.createElement("section");
    box.style.cssText = "padding:10px 15px;border-radius:18px;background:color-mix(in srgb,var(--bern-surface-raised) 78%,transparent);backdrop-filter:blur(18px);-webkit-backdrop-filter:blur(18px);border:1px solid var(--bern-glass-border);box-shadow:0 2px 9px #0002";
    root.append(box);
    return box;
  };
  const button = (action) => {
    const el = document.createElement("button");
    el.type = "button";
    el.style.cssText = "color:inherit;background-color:ButtonFace";
    el.onclick = action;
    return el;
  };
  const approval = card(), heading = document.createElement("strong"), details = document.createElement("div");
  details.style.cssText = "max-height:72px;overflow:auto;white-space:pre-wrap;overflow-wrap:anywhere;margin:5px 0";
  const bar = document.createElement("div");
  bar.style.cssText = "display:flex;justify-content:flex-end;gap:8px";
  const yes = button(actions.allow), no = button(actions.decline);
  bar.append(no, yes);
  approval.append(heading, details, bar);
  const compose = card(), row = document.createElement("div"), input = document.createElement("input");
  const placeholderStyle = document.createElement("style");
  placeholderStyle.textContent = ".erika-chat-dock-input::placeholder{color:var(--bern-text-secondary,GrayText);opacity:.85}"; // bern-ignore-l10n
  root.append(placeholderStyle);
  input.className = "erika-chat-dock-input";
  row.style.cssText = "display:flex;gap:10px;align-items:center";
  input.style.cssText = "flex:1;min-width:0;background:transparent;color:inherit;border:0;font:inherit";
  input.oninput = () => actions.setMessage(input.value);
  input.onkeydown = e => {
    if (e.key === "Enter" && !e.isComposing && !props.busy() && input.value.trim()) {e.preventDefault(); actions.send();}
  };
  const send = button(() => props.busy() ? actions.stop() : actions.send());
  const status = document.createElement("small");
  status.style.color = "var(--bern-text-secondary, GrayText)";
  row.append(input, send);
  compose.append(row, status);
  let sent = props.sent();
  effect(() => {
    if (sent !== props.sent()) { sent = props.sent(); actions.setMessage(""); }
    if (input.value !== props.message()) input.value = props.message();
    input.placeholder = input.ariaLabel = props.messageLabel();
    send.textContent = props.busy() ? props.stopLabel() : props.sendLabel();
    send.disabled = !props.busy() && !props.message().trim();
    approval.hidden = !props.approval();
    heading.textContent = props.heading();
    details.textContent = props.details();
    yes.textContent = props.allowLabel(); no.textContent = props.declineLabel();
    status.textContent = [props.fromLibrary() ? props.libraryTitle() : props.source(), props.notice()].filter(Boolean).join(" · ");
  });
  return root;
}
