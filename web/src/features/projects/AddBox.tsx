import { useState, type KeyboardEvent, type SyntheticEvent } from "react";
import { Button } from "../../ui/Button";
import { TextArea, TextField } from "../../ui/Field";

/**
 * A box that adds something at once (a comment, a subtask), for inside the task's form. It is not a form itself: a browser does not pass the
 * submit of a form inside a form on, it reloads the page. What is typed here is no change to the task either.
 */
export function AddBox({ label, placeholder, button, onAdd, className }: { label: string; placeholder?: string; button?: string; onAdd: (text: string) => void; className?: string }) {
  const [text, setText] = useState("");
  const add = () => { const v = text.trim(); if (v) { onAdd(v); setText(""); } };
  const keep = (e: SyntheticEvent) => e.stopPropagation();
  const onKeyDown = (e: KeyboardEvent) => { if (e.key === "Enter") { e.preventDefault(); if (!e.nativeEvent.isComposing) add(); } };
  const field = { value: text, onChange: setText, dir: "auto", label, ...(placeholder ? { placeholder } : {}) } as const;
  return (
    <div className={className} onInput={keep} onChange={keep}>
      {button ? <div className="grid gap-2"><TextArea rows={2} {...field} /><div><Button kind="primary" size="sm" onPress={add}>{button}</Button></div></div>
        : <TextField {...field} onKeyDown={onKeyDown} />}
    </div>
  );
}
