# HRYUK Syntax

Statements end at a newline. `#` starts a comment. Identifiers accept Unicode letters, digits after the first character, and `_`.

```hryk
ЧЕЛ имя = "Вася"
ЧЕЛ числа = [10, 20, 30]
КРИК имя + " знает " + числа[1]

ЕСЛИ Длина(имя) > 2 ТОГДА
    КРИК "ЗДАРОВА"
ИНАЧЕ
    КРИК "ПРИВЕТ"
КОНЕЦ

ФУНКЦИЯ сумма(а, б)
    ВЕРНИ а + б
КОНЕЦ
КРИК сумма(20, 22)
```

Operators from highest to lowest precedence: unary `-`, `!`, `НЕ`; `*`, `/`, `%`; `+`, `-`; comparisons; `==`, `!=`; `И`; `ИЛИ`. `И` and `ИЛИ` short-circuit. `ИСТИНА`, `ЛОЖЬ`, and `ПУСТО` are literals.

Loops use `ПОКА condition ... КОНЕЦ`; `ПРЕРВИ` and `ПРОДОЛЖАЙ` control the innermost loop. `ПОПЫТКА ... СПАСАЙСЯ имя ... КОНЕЦ` catches runtime errors and binds their message as a string. `ПЕРЕПОЛОХ expression` raises a catchable runtime error. `АХУЕТЬ expression` raises an error when the expression is false. `НАЧАЛЬНИК` ends execution.

Runtime values are numbers (`f64`), strings, booleans, null, arrays, and functions. Arrays are mutable through `Добавить(array, value)` and `УдалитьПоследний(array)`; indexing starts at zero. Conditions treat only `ЛОЖЬ` and `ПУСТО` as false.

Built-ins: `Длина(value)`, `Строка(value)`, `Число(value)`, `Абсолютное(number)`, `Случайное(min, max)`, `Время()`, `Ввод([prompt])`, `Добавить(array, value)`, and `УдалитьПоследний(array)`. `Время` returns Unix seconds. `Случайное` uses system time as a lightweight seed and is not suitable for security. `Число` accepts numeric strings and numbers.

The compiler and VM support this syntax, including catchable runtime errors. Use `hryuk check file.hryk` to check syntax, known names, control-flow placement, and compiler support without running the program.
