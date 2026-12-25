import {
    forwardRef,
    useId,
    useState,
    type InputHTMLAttributes,
    type ReactNode,
} from "react";

import { Eye, EyeOff } from "lucide-react";
import { cn } from "../lib/utils";
import { BorderLabel } from "./BorderLabel";


export interface InputProps
    extends InputHTMLAttributes<HTMLInputElement> {
    label?: ReactNode;
    /** border: label đè lên mép trên của ô, đỡ tốn chiều cao. */
    labelPosition?: "top" | "left" | "right" | "border";
    labelWidth?: number;
    error?: string;
    icon?: ReactNode;
    password?: boolean;
    sizeInput?: 'sm' | 'xs';
    classInput?: string;
}

const Input = forwardRef<HTMLInputElement, InputProps>(
    (
        {
            label,
            labelPosition = "top",
            labelWidth,
            error,
            icon,
            password = false,
            className,
            type,
            disabled,
            sizeInput = 'sm',
            classInput,
            required,
            ...props
        },
        ref
    ) => {
        const autoId = useId();
        const border = labelPosition === "border";
        const [showPassword, setShowPassword] = useState(false);

        const inputType = password
            ? showPassword
                ? "text"
                : "password"
            : type;

        const wrapperClass =
            labelPosition === "top" || border
                ? "group relative flex flex-col gap-1"
                : "flex items-center gap-3";

        const labelClass =
            labelPosition === "top"
                ? "flex gap-1 items-center font-medium"
                : "flex gap-1 items-center font-medium whitespace-nowrap";

        return (
            <div className={cn("w-full", wrapperClass,
                sizeInput === "sm" ? "text-sm" : "text-xs"
            )}>
                {label && border && (
                    <BorderLabel htmlFor={props.id ?? autoId} required={required}>{label}</BorderLabel>
                )}
                {label && !border && (
                    <label className={labelClass} style={{ width: labelWidth }}>
                        {label} {required && <span className="text-red-500">*</span>}
                    </label>
                )}

                <div
                    className={cn(
                        "flex w-full h-6 min-w-0 items-center border bg-white px-3",
                        "transition-colors",
                        "focus-within:border-(--primary)",
                        error ? "border-red-500" : "border-(--border)",
                        disabled && "opacity-60",
                        sizeInput === "sm" ? "rounded-sm h-7" : "rounded-sm h-7",
                        border && "h-8",
                        classInput
                    )}
                >
                    {icon && (
                        <span className="mr-2 text-gray-500">
                            {icon}
                        </span>
                    )}

                    <input
                        ref={ref}
                        type={inputType}
                        disabled={disabled}
                        className={cn(
                            "flex-1 min-w-0 bg-transparent outline-none",
                            "appearance-none",
                            "placeholder:text-gray-400",
                            className
                        )}
                        {...props}
                        id={props.id ?? (border ? autoId : undefined)}
                    />

                    {password && (
                        <button
                            type="button"
                            tabIndex={-1}
                            onClick={() =>
                                setShowPassword((v) => !v)
                            }
                            className="ml-2 flex h-6 w-6 items-center justify-center rounded hover:bg-gray-100"
                        >
                            {showPassword ? (
                                <EyeOff size={16} />
                            ) : (
                                <Eye size={16} />
                            )}
                        </button>
                    )}
                </div>

                {error && (
                    <span className="text-xs text-red-500">
                        {error}
                    </span>
                )}
            </div>
        );
    }
);

Input.displayName = "Input";

export default Input;