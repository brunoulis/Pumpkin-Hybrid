#!/usr/bin/env python3
"""Translates HotSpot's x86_64 libm stubs (stubGenerator_x86_64_{sin,...}.cpp of the JDK the
oracle runs) into GNU assembly, instruction for instruction, so `Math.sin` and friends give the
JVM's bits. Usage: translate.py <directory with the .cpp files> > src/aot/general_libm.S

The stubs are GPLv2 code from OpenJDK; the generated file keeps their notice."""

import re
import sys

STUBS = [('sin', 'Sin'), ('cos', 'Cos'), ('tan', 'Tan'), ('exp', 'Exp'), ('log', 'Log'),
         ('log', 'Log10'), ('pow', 'Pow'), ('cbrt', 'Cbrt'), ('tanh', 'Tanh')]

R32 = {'rax': 'eax', 'rbx': 'ebx', 'rcx': 'ecx', 'rdx': 'edx', 'rsi': 'esi', 'rdi': 'edi',
       'rbp': 'ebp', 'rsp': 'esp', **{f'r{i}': f'r{i}d' for i in range(8, 16)}}
R16 = {'rax': 'ax', 'rbx': 'bx', 'rcx': 'cx', 'rdx': 'dx', 'rsi': 'si', 'rdi': 'di',
       **{f'r{i}': f'r{i}w' for i in range(8, 16)}}
CONDITIONS = {'above': 'ja', 'aboveEqual': 'jae', 'below': 'jb', 'belowEqual': 'jbe',
              'equal': 'je', 'notEqual': 'jne', 'zero': 'jz', 'notZero': 'jnz',
              'greater': 'jg', 'greaterEqual': 'jge', 'less': 'jl', 'lessEqual': 'jle',
              'negative': 'js', 'positive': 'jns', 'carrySet': 'jc', 'carryClear': 'jnc',
              'parity': 'jp', 'noParity': 'jnp', 'overflow': 'jo', 'noOverflow': 'jno'}
# HotSpot name: (GNU name, general register width, memory operand size).
OPS = {}
for name in 'mov and add cmp sub shr or shl test neg xor sar bsr not mul'.split():
    OPS[name + 'l'] = (name, 32, 'dword')
for name in 'add shr shl imul or sub cmp sbb and bsr'.split():
    OPS[name + 'q'] = (name, 64, 'qword')
OPS.update({
    'movw': ('mov', 16, 'word'), 'cmp64': ('cmp', 64, 'qword'), 'mov64': ('movabs', 64, None),
    'lea': ('lea', 64, ''), 'movdl': ('movd', 32, 'dword'), 'movdq': ('movq', 64, 'qword'),
    'cvtsi2sdl': ('cvtsi2sd', 32, 'dword'), 'cvtsi2sdq': ('cvtsi2sd', 64, 'qword'),
    'cvttsd2sil': ('cvttsd2si', 32, 'qword'), 'cvttsd2siq': ('cvttsd2si', 64, 'qword'),
    'cvtsd2siq': ('cvtsd2si', 64, 'qword'), 'pextrw': ('pextrw', 32, 'word'),
    'pinsrw': ('pinsrw', 32, 'word'), 'mulss': ('mulss', 32, 'dword'),
})
for name in 'movsd addsd mulsd subsd divsd ucomisd sqrtsd movddup'.split():
    OPS[name] = (name, 64, 'qword')
for name in ('movdqu mulpd xorpd addpd pshufd psrlq psllq pand por unpckhpd subpd andpd '
             'movapd unpcklpd paddd rcpps psrld movlhps orpd paddq pxor cvttpd2dq cvtdq2pd '
             'psubd psrad andnpd').split():
    OPS[name] = (name, 64, 'xmmword')


def split_arguments(text):
    parts, depth, current = [], 0, ''
    for char in text:
        if char == ',' and depth == 0:
            parts.append(current.strip())
            current = ''
            continue
        depth += char == '('
        depth -= char == ')'
        current += char
    if current.strip():
        parts.append(current.strip())
    return parts


class Stub:
    def __init__(self, prefix, symbols):
        self.prefix, self.symbols = prefix, symbols

    def symbol(self, expression):
        name, _, offset = expression.partition('+')
        name = name.strip()
        target = self.symbols.get(name)
        if target is None:
            raise ValueError(f'tabla desconocida {name}')
        return f'{target}+{offset.strip()}' if offset else target

    def memory(self, operand, size):
        prefix = f'{size} ptr ' if size else ''
        inner = re.fullmatch(r'(?:External)?Address\((.*)\)', operand, re.S).group(1)
        parts = split_arguments(inner)
        if operand.startswith('ExternalAddress'):
            return f'{prefix}[rip+{self.symbol(parts[0])}]'
        if len(parts) == 1 and not re.fullmatch(r'r\w+', parts[0]):
            return f'{prefix}[rip+{self.symbol(parts[0])}]'
        base, rest = parts[0], parts[1:]
        address = base
        if rest and rest[0].startswith('r'):
            index, scale, rest = rest[0], '1', rest[1:]
            if rest and rest[0].startswith('Address::times'):
                scale, rest = re.search(r'(\d)', rest[0]).group(1), rest[1:]
            address += f'+{index}*{scale}'
        if rest and rest[0] not in ('0', ''):
            address += f'+{rest[0]}' if not rest[0].startswith('-') else rest[0]
        return f'{prefix}[{address}]'

    def instruction(self, name, arguments):
        gnu, width, size = OPS.get(name, (name, 64, None))
        operands = []
        external = any('External' in a or re.fullmatch(r'Address\([A-Za-z_][\w ]*(\+ *\d+)?\)', a) for a in arguments)
        for at, argument in enumerate(arguments):
            if '/*rscratch*/' in argument:
                continue
            # The scratch register HotSpot may need for a far table: RIP-relative here.
            if external and at == len(arguments) - 1 and argument in R32:
                continue
            if 'Address(' in argument:
                operands.append(self.memory(argument, size))
            elif re.fullmatch(r'xmm\d+', argument):
                operands.append(argument)
            elif argument in R32:
                operands.append({32: R32, 16: R16}.get(width, {}).get(argument, argument))
            else:
                operands.append(argument.rstrip('ULul') if re.fullmatch(r'-?(0x)?[0-9a-fA-F]+[ULul]*', argument) else argument)
        # A general register makes `movq` a plain move, and `movq xmm, xmm` stays SSE.
        if name == 'movq' and any(o in R32 for o in operands):
            gnu = 'mov'
            operands = [o.replace('xmmword ptr', 'qword ptr') for o in operands]
        if name == 'movq' and not any(o in R32 for o in operands):
            operands = [o.replace('xmmword ptr', 'qword ptr') for o in operands]
        if name in ('movq',) and size is None:
            operands = [o.replace('[', 'qword ptr [', 1) if o.startswith('[') else o for o in operands]
        # One operand of a shift is the register, shifted by `cl`.
        if gnu in ('shr', 'shl', 'sar') and len(operands) == 1:
            operands.append('cl')
        return f'    {gnu} {", ".join(operands)}'


def tables(text, prefix):
    found = {}
    out = []
    for match in re.finditer(
            r'ATTRIBUTE_ALIGNED\((\d+)\)\s*static\s+const\s+(juint|jushort|julong|double)\s+_(\w+)\[\]\s*=\s*\{(.*?)\};',
            text, re.S):
        align, kind, name, body = match.groups()
        values = [v for v in re.sub(r'//[^\n]*|/\*.*?\*/', '', body, flags=re.S).replace('\n', ' ').split(',') if v.strip()]
        values = [v.strip().rstrip('ULul') for v in values]
        directive = {'juint': '.long', 'jushort': '.short', 'julong': '.quad', 'double': '.double'}[kind]
        label = f'{prefix}{name}'
        found['_' + name] = label
        out.append(f'    .balign {align}\n{label}:')
        for at in range(0, len(values), 4):
            out.append(f'    {directive} {", ".join(values[at:at + 4])}')
    return found, out


def body(text, function):
    start = text.index(f'address StubGenerator::generate_libm{function}()')
    end = text.index('return start;', start)
    return text[start:end]


def translate(directory):
    constants = open(f'{directory}/constants.cpp').read()
    shared, data = tables(constants, 'hs_')
    names = {}
    for match in re.finditer(r'address StubGenerator::(\w+)\s*=\s*\(address\)(_\w+);', constants):
        names[match.group(1)] = shared[match.group(2)]
    code = []
    seen_files = set()
    file_tables = {}
    for file, function in STUBS:
        text = open(f'{directory}/{file}.cpp').read()
        if file not in seen_files:
            seen_files.add(file)
            local, extra = tables(text, f'hs_{file}_')
            file_tables[file] = local
            data += extra
        local = file_tables[file]
        source = body(text, function)
        symbols = dict(names)
        for match in re.finditer(r'address\s+(\w+)\s*=\s*\(address\)\s*(_\w+)\s*;', text):
            if match.group(2) in local:
                symbols[match.group(1)] = local[match.group(2)]
        for match in re.finditer(r'address\s+(\w+)\s*=\s*\(address\)\s*(_\w+)\s*;', source):
            symbols[match.group(1)] = local.get(match.group(2)) or shared[match.group(2)]
        stub = Stub(f'.L{function}_', symbols)
        exported = f'pumpkin_hotspot_{function.lower()}'
        code.append(f'    .globl {exported}\n    .hidden {exported}\n    .type {exported}, @function\n    .p2align 4\n{exported}:')
        source = re.sub(r'#ifdef _WIN64.*?#endif', '', source, flags=re.S)
        # SSE3 is assumed: `movddup` and its `movlhps` fallback give the same bits.
        source = re.sub(r'if \(VM_Version::supports_sse3\(\)\) \{(.*?)\}\s*else\s*\{.*?\}', r'\1', source, flags=re.S)
        source = re.sub(r'/\*(?!rscratch).*?\*/', '', source, flags=re.S)
        for line in source.split(';'):
            line = re.sub(r'//[^\n]*', '', line).strip()
            match = re.search(r'__\s+(\w+)\((.*)\)\s*$', line, re.S)
            if not match:
                continue
            name, arguments = match.group(1), split_arguments(match.group(2).replace('\n', ' '))
            if name == 'pc':
                continue
            if name == 'bind':
                code.append(f'{stub.prefix}{arguments[0]}:')
            elif name in ('jcc', 'jccb'):
                condition = arguments[0].removeprefix('Assembler::')
                code.append(f'    {CONDITIONS[condition]} {stub.prefix}{arguments[1]}')
            elif name in ('jmp', 'jmpb'):
                code.append(f'    jmp {stub.prefix}{arguments[0]}')
            elif name == 'enter':
                code.append('    push rbp\n    mov rbp, rsp')
            elif name == 'leave':
                code.append('    leave')
            elif name == 'ret':
                code.append('    ret')
            elif name in ('push', 'pop'):
                code.append(f'    {name} {arguments[0]}')
            else:
                code.append(stub.instruction(name, arguments))
        code.append(f'    .size {exported}, .-{exported}')
    header = '\n'.join('# ' + line for line in open(f'{directory}/sin.cpp').read().split('*/')[0].splitlines()[1:])
    return ('# Generated by benchmarks/general_aot/hotspot/translate.py from HotSpot\'s\n'
            '# stubGenerator_x86_64_*.cpp; do not edit. Their notice:\n' + header + '\n'
            '    .intel_syntax noprefix\n    .set INT_MIN, 0x80000000\n    .section .rodata\n' + '\n'.join(data) +
            '\n    .text\n' + '\n'.join(code) + '\n    .section .note.GNU-stack,"",@progbits\n')


if __name__ == '__main__':
    sys.stdout.write(translate(sys.argv[1]))
