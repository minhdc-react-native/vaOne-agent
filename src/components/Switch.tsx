import React, { forwardRef } from "react";
import { cn } from "../lib/utils";
import clsx from "clsx";
import { Tooltip } from "./Tooltip/Tooltip";

export interface SwitchProps {
    checked: boolean;
    onChange: (checked: boolean) => void;
    label?: string;
    description?: string;
    disabled?: boolean;
    className?: string;
    labelClass?: string;
    contentHelp?: React.ReactNode
}

const Switch = forwardRef<HTMLButtonElement, SwitchProps>(
    (
        {
            checked,
            onChange,
            label,
            description,
            disabled = false,
            className,
            labelClass,
            contentHelp
        },
        ref
    ) => {
        return (
            <div
                className={cn(
                    "flex items-center justify-between gap-3",
                    className
                )}
            >
                {(label || description) && (
                    <div className="flex flex-1 flex-col">
                        {label && (
                            <span className={clsx("text-sm font-medium flex gap-2", labelClass)}>
                                {label} {contentHelp && <Tooltip content={contentHelp}><span className="text-info cursor-pointer font-semibold">?</span></Tooltip>}
                            </span>
                        )}

                        {description && (
                            <span className="text-xs text-gray-500">
                                {description}
                            </span>
                        )}
                    </div>
                )}

                <button
                    ref={ref}
                    type="button"
                    role="switch"
                    aria-checked={checked}
                    disabled={disabled}
                    onClick={() => onChange(!checked)}
                    className={cn(
                        "relative inline-flex h-[11px] w-[19px] shrink-0 rounded-full",
                        // Vùng bấm cao hơn phần nhìn thấy 2px mỗi phía
                        "before:absolute before:-inset-y-0.5 before:inset-x-0 before:content-['']",
                        "transition-colors duration-200",
                        "focus:outline-none focus-visible:ring-2 focus-visible:ring-success/40",
                        disabled ? "cursor-not-allowed opacity-50" : "hover:cursor-pointer",
                        checked
                            ? "bg-success"
                            : "bg-gray-300"
                    )}
                >
                    <span
                        className={cn(
                            "absolute top-0.5 left-0.5",
                            "h-[7px] w-[7px] rounded-full bg-white shadow",
                            "transition-transform duration-200",
                            checked && "translate-x-[8px]"
                        )}
                    />
                </button>
            </div>
        );
    }
);

Switch.displayName = "Switch";

export default Switch;