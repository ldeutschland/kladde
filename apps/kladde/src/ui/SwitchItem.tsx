export function SwitchItem({
  label,
  pressed,
  toggle,
}: {
  label: string;
  pressed: boolean;
  toggle: () => void;
}) {
  return (
    <button className="switchitem" aria-pressed={pressed} onClick={toggle}>
      {label}
      <span className="switch" />
    </button>
  );
}
