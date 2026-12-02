#!/usr/bin/env python3
"""前端调用审计：从 src/*.ts 提取所有 invoke("xxx") 调用的命令名，与
lib.rs 的 generate_handler! 注册列表比对。

- 被前端调用但未注册的命令：运行时必然失败，脚本以 exit 1 报错（门禁）。
- 已注册但前端从未调用的命令：仅打印警告清单，不失败（可能是预留 API
  或仅供其他端调用）。

invoke 的泛型参数可能包含一层花括号（如 invoke<{ a: string }>("x")），
因此用带深度计数的小型扫描器定位调用点，而不是简单正则。
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SRC_TS = ROOT / "src"
LIB_RS = ROOT / "src-tauri" / "src" / "lib.rs"


def registered_commands() -> set:
    lib = LIB_RS.read_text(encoding="utf-8")
    handler = re.search(r"generate_handler!\[(.*?)\]", lib, re.S)
    if not handler:
        print("ERROR: generate_handler! not found in lib.rs")
        sys.exit(1)
    return set(re.findall(r"([a-zA-Z0-9_]+)\s*,", handler.group(1)))


def extract_invoke_calls(text: str):
    """返回 (命令名集合, 无法解析的 invoke 出现次数)。"""
    calls = set()
    unparsed = 0
    for m in re.finditer(r"\binvoke\b", text):
        i = m.end()
        n = len(text)
        # 跳过空白与可选的泛型参数 <...>（深度计数，花括号/尖括号都计）。
        while i < n and text[i] in " \t\r\n":
            i += 1
        if i < n and text[i] == "<":
            depth = 0
            while i < n:
                ch = text[i]
                if ch in "<{":
                    depth += 1
                elif ch in ">}":
                    depth -= 1
                    if depth == 0:
                        i += 1
                        break
                i += 1
            while i < n and text[i] in " \t\r\n":
                i += 1
        if i < n and text[i] == "(":
            i += 1
            while i < n and text[i] in " \t\r\n":
                i += 1
            if i < n and text[i] in "\"'":
                quote = text[i]
                j = text.find(quote, i + 1)
                if j != -1:
                    name = text[i + 1 : j]
                    if re.fullmatch(r"[a-zA-Z0-9_]+", name):
                        calls.add(name)
                        continue
            unparsed += 1
        else:
            # 不是调用点（如 import 语句中的标识符），忽略。
            pass
    return calls, unparsed


def extract_wrapper_calls(text: str) -> set:
    """已知分发包装 callCommand("xxx", ...) 的字面量命令名。

    main.ts 的 callCommand 是唯一的动态分发点（内部 invoke(cmd, args)），
    其全部调用点都传字面量命令名，因此把这些字面量一并纳入审计，
    动态通道即被完整覆盖。
    """
    return set(re.findall(r"\bcallCommand\s*\(\s*\"([a-zA-Z0-9_]+)\"", text))


def main() -> int:
    registered = registered_commands()
    called = {}
    unparsed_total = 0
    for ts in sorted(SRC_TS.glob("*.ts")):
        text = ts.read_text(encoding="utf-8")
        calls, unparsed = extract_invoke_calls(text)
        calls |= extract_wrapper_calls(text)
        unparsed_total += unparsed
        for name in calls:
            called.setdefault(name, []).append(ts.name)

    called_names = set(called)
    not_registered = sorted(called_names - registered)
    never_called = sorted(registered - called_names)

    print(f"registered commands: {len(registered)}")
    print(f"frontend-invoked commands: {len(called_names)}")
    if unparsed_total:
        print(f"NOTE: {unparsed_total} dynamic invoke dispatch point(s) "
              "(callCommand internals); its literal call sites are audited "
              "via extract_wrapper_calls")

    if never_called:
        print(f"\nWARNING (not failing): {len(never_called)} registered command(s) "
              "never invoked from src/*.ts:")
        for name in never_called:
            print(f"  {name}")

    if not_registered:
        print(f"\nERROR: {len(not_registered)} command(s) invoked from the frontend "
              "but NOT registered in lib.rs:")
        for name in not_registered:
            files = ", ".join(sorted(set(called[name])))
            print(f"  {name} (called in: {files})")
        return 1

    print("\nOK: every frontend-invoked command is registered")
    return 0


if __name__ == "__main__":
    sys.exit(main())
