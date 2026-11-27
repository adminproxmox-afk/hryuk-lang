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

Loops use `ПОКА condition ... КОНЕЦ`, the counted form `ДЛЯ i ОТ start ДО end ... КОНЕЦ`, or array iteration `ДЛЯ КАЖДОГО элемент В массив ... КОНЕЦ`. Counted loops increment by one, include `start`, exclude `end`, and evaluate each bound once before entering the loop. Array iteration evaluates the array once and fixes its initial length; replacements to elements are visible, while appended elements are skipped. `ПРЕРВИ` and `ПРОДОЛЖАЙ` control the innermost loop. `ПОПЫТКА ... СПАСАЙСЯ имя ... КОНЕЦ` catches runtime errors and binds their message as a string. `ПЕРЕПОЛОХ expression` raises a catchable runtime error. `АХУЕТЬ expression` raises an error when the expression is false. `НАЧАЛЬНИК` ends execution.

Runtime values are numbers (`f64`), strings, booleans, null, arrays, and functions. Arrays are mutable through indexed assignment (`числа[1] = 42`), `Добавить(array, value)`, and `УдалитьПоследний(array)`; indexing starts at zero. Conditions treat only `ЛОЖЬ` and `ПУСТО` as false.

Built-ins: `Длина(value)`, `Строка(value)`, `Число(value)`, `Абсолютное(number)`, `Случайное(min, max)`, `Время()`, `Ввод([prompt])`, `Добавить(array, value)`, and `УдалитьПоследний(array)`. String built-ins are `Содержит(text, part)`, `НачинаетсяС(text, prefix)`, `ЗаканчиваетсяНа(text, suffix)`, `Разделить(text, separator)`, `Объединить(parts, separator)`, `Заменить(text, from, to)`, `Найти(text, part)`, `ВерхнийРегистр(text)`, `НижнийРегистр(text)`, and `Обрезать(text)`. `Найти` returns a zero-based Unicode character offset or `-1`. `Объединить` requires an array of strings. File built-ins are `ФайлЧитать(path)`, `ФайлЗаписать(path, text)`, `ФайлДобавить(path, text)`, `ФайлСуществует(path)`, and `ФайлУдалить(path)`. They use the process working directory for relative paths and surface operating-system errors as runtime errors. `Время` returns Unix seconds. `Случайное` uses system time as a lightweight seed and is not suitable for security. `Число` accepts numeric strings and numbers.

The compiler and VM support this syntax, including catchable runtime errors. Use `hryuk check file.hryk` to check syntax, known names, control-flow placement, and compiler support without running the program.
