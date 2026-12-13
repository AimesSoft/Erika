export function mount({ props, effect }) {
  const root = document.createElement("div");
  root.style.cssText = "position:relative;width:100%;pointer-events:none;box-sizing:border-box";

  const makeBlurLayer = (radius, heightPct, mask) => {
    const layer = document.createElement("div");
    layer.style.cssText =
      `position:absolute;inset:0 0 auto 0;height:${heightPct}%;pointer-events:none;` +
      `backdrop-filter:blur(${radius}px);-webkit-backdrop-filter:blur(${radius}px);` +
      `mask-image:${mask};-webkit-mask-image:${mask};`;
    return layer;
  };

  const backdrop = document.createElement("div");
  backdrop.style.cssText = "position:relative;width:100%;pointer-events:none";
  backdrop.append(
    makeBlurLayer(6, 100, "linear-gradient(to bottom, #000 0%, #000 34%, rgba(0,0,0,.6) 62%, transparent 100%)"),
    makeBlurLayer(14, 72, "linear-gradient(to bottom, #000 0%, rgba(0,0,0,.7) 44%, transparent 100%)"),
    makeBlurLayer(22, 48, "linear-gradient(to bottom, rgba(0,0,0,.7) 0%, transparent 100%)")
  );
  const tint = document.createElement("div");
  tint.style.cssText =
    "position:absolute;inset:0 0 auto 0;height:68%;pointer-events:none;" +
    "background:linear-gradient(to bottom, color-mix(in srgb, var(--bern-surface, Canvas) 44%, transparent) 0%, transparent 100%)";
  backdrop.append(tint);

  root.append(backdrop);

  effect(() => {
    const macBar = Boolean(props.macBar());
    backdrop.style.height = `${macBar ? 92 : 76}px`;
  });

  return root;
}
