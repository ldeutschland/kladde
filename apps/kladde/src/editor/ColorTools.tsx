import { useEffect, useRef, useState } from "react";
import { isTouchDevice, type BlockNoteEditor } from "@blocknote/core";
import {
  useBlockNoteEditor,
  useComponentsContext,
  useEditorState,
  usePortalElement,
} from "@blocknote/react";
import { Highlighter } from "lucide-react";
import type { T } from "../locale/locale";
import {
  activeColor,
  applyColor,
  COLOR_WORDS,
  COLORS,
  isHighlighted,
  penColor,
  toggleHighlight,
  type Color,
  type ColorTarget,
} from "./colors";

const HIGHLIGHT_SHORTCUT = "⌘⇧H";

interface Paint {
  text: Color | null;
  highlight: Color | null;
  highlighted: boolean;
  pen: Color;
}

type Pick = (target: ColorTarget, color: Color | null) => void;

function selectsText(editor: BlockNoteEditor) {
  const blocks = editor.getSelection()?.blocks ?? [
    editor.getTextCursorPosition().block,
  ];

  return blocks.some((block) => block.content !== undefined);
}

function readPaint(editor: BlockNoteEditor): Paint | null {
  if (!editor.isEditable || !selectsText(editor)) return null;

  return {
    text: activeColor(editor, "textColor"),
    highlight: activeColor(editor, "backgroundColor"),
    highlighted: isHighlighted(editor),
    pen: penColor(),
  };
}

function usePaint(editor: BlockNoteEditor) {
  return useEditorState({
    editor,
    selector: ({ editor: current }) => readPaint(current),
  });
}

function paintAttributes(target: ColorTarget, color: Color | null) {
  const value = color ?? undefined;

  return target === "textColor"
    ? { "data-text-color": value }
    : { "data-background-color": value };
}

function PenIcon({ color }: { color: Color }) {
  return (
    <span className="painticon">
      <Highlighter size={16} />
      <span className="paintbar" data-text-color={color} />
    </span>
  );
}

function LetterIcon({ paint }: { paint: Paint }) {
  return (
    <span className="painticon">
      <span
        className="paintletter"
        {...paintAttributes("textColor", paint.text)}
        {...paintAttributes("backgroundColor", paint.highlight)}
      >
        A
      </span>
      <span className="paintbar" data-rainbow />
    </span>
  );
}

function PaintDot({
  target,
  color,
  pressed,
  label,
  pick,
  autoFocus,
}: {
  target: ColorTarget;
  color: Color | null;
  pressed: boolean;
  label: string;
  pick: Pick;
  autoFocus: boolean;
}) {
  const button = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (autoFocus) button.current?.focus({ preventScroll: true });
  }, [autoFocus]);

  return (
    <button
      ref={button}
      type="button"
      className="paintdot"
      data-target={target}
      data-none={color === null || undefined}
      title={label}
      aria-label={label}
      aria-pressed={pressed}
      onPointerDown={(event) => event.preventDefault()}
      onMouseDown={(event) => event.preventDefault()}
      onClick={() => pick(target, color)}
    >
      <span {...paintAttributes(target, color)}>A</span>
    </button>
  );
}

function PaintGroup({
  label,
  target,
  active,
  pick,
  t,
  focusActive = false,
}: {
  label: string;
  target: ColorTarget;
  active: Color | null;
  pick: Pick;
  t: T;
  focusActive?: boolean;
}) {
  return (
    <div className="paintgroup" role="group" aria-label={label}>
      <span className="paintlabel">{label}</span>
      <div className="paintdots">
        <PaintDot
          target={target}
          color={null}
          pressed={active === null}
          label={t("noColor")}
          pick={pick}
          autoFocus={focusActive && active === null}
        />
        {COLORS.map((color) => (
          <PaintDot
            key={color}
            target={target}
            color={color}
            pressed={active === color}
            label={t(COLOR_WORDS[color])}
            pick={pick}
            autoFocus={focusActive && active === color}
          />
        ))}
      </div>
    </div>
  );
}

export function HighlightButton({ t }: { t: T }) {
  const Components = useComponentsContext()!;
  const editor = useBlockNoteEditor();
  const paint = usePaint(editor);

  if (!paint) return null;

  return (
    <Components.FormattingToolbar.Button
      className="bn-button"
      label={t("toolMarker")}
      mainTooltip={t("toolMarker")}
      secondaryTooltip={HIGHLIGHT_SHORTCUT}
      isSelected={paint.highlighted}
      icon={<PenIcon color={paint.highlight ?? paint.pen} />}
      onClick={() => {
        editor.focus();
        toggleHighlight(editor);
      }}
    />
  );
}

export function ColorButton({ t }: { t: T }) {
  const Components = useComponentsContext()!;
  const editor = useBlockNoteEditor();
  const portalElement = usePortalElement();
  const paint = usePaint(editor);
  const [open, setOpen] = useState(false);

  if (!paint) return null;

  const show = (next: boolean) => {
    setOpen(next);
    if (!next) editor.focus();
  };
  const pick: Pick = (target, color) => {
    applyColor(editor, target, color);
    show(false);
  };

  return (
    <Components.Generic.Popover.Root
      open={open}
      onOpenChange={show}
      portalElement={portalElement}
    >
      <Components.Generic.Popover.Trigger>
        <Components.FormattingToolbar.Button
          className="bn-button"
          label={t("colors")}
          mainTooltip={t("colors")}
          isSelected={open}
          icon={<LetterIcon paint={paint} />}
          onClick={() => show(!open)}
        />
      </Components.Generic.Popover.Trigger>
      <Components.Generic.Popover.Content
        className="bn-popover-content bn-panel-popover paintpalette"
        variant="panel-popover"
      >
        <PaintGroup
          label={t("textColor")}
          target="textColor"
          active={paint.text}
          pick={pick}
          t={t}
          focusActive={!isTouchDevice()}
        />
        <PaintGroup
          label={t("toolMarker")}
          target="backgroundColor"
          active={paint.highlight}
          pick={pick}
          t={t}
        />
      </Components.Generic.Popover.Content>
    </Components.Generic.Popover.Root>
  );
}
