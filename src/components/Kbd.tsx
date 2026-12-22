/** Render an accelerator like "Ctrl+Shift+S" as key caps. */
export function Keys({ accel }: { accel: string }) {
  const parts = accel ? accel.split("+") : [];
  return (
    <span className="kbd-row">
      {parts.map((p, i) => (
        <span className="kbd" key={i}>{p}</span>
      ))}
    </span>
  );
}
