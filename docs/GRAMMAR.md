# Grammar (EBNF)

```ebnf
program      = { statement } ;
statement    = "КРИК" expression | "ЧЕЛ" IDENT [ "=" expression ]
             | IDENT "=" expression | "ЕСЛИ" expression "ТОГДА" NL block
               [ "ИНАЧЕ" NL block ] "КОНЕЦ"
             | "ПОКА" expression NL block "КОНЕЦ"
             | "ФУНКЦИЯ" IDENT "(" [ IDENT { "," IDENT } ] ")" NL block "КОНЕЦ"
             | "ВЕРНИ" [ expression ] | "ПРЕРВИ" | "ПРОДОЛЖАЙ"
             | "АХУЕТЬ" expression | "ПЕРЕПОЛОХ" expression
             | "ПОПЫТКА" NL block "СПАСАЙСЯ" IDENT NL block "КОНЕЦ"
             | "НАЧАЛЬНИК" | expression ;
block        = { statement NL } ;
expression   = logical_or ;
logical_or   = logical_and { "ИЛИ" logical_and } ;
logical_and  = equality { "И" equality } ;
equality     = comparison { ( "==" | "!=" ) comparison } ;
comparison   = term { ( ">" | ">=" | "<" | "<=" ) term } ;
term         = factor { ( "+" | "-" ) factor } ;
factor       = unary { ( "*" | "/" | "%" ) unary } ;
unary        = ( "!" | "-" | "НЕ" ) unary | postfix ;
postfix      = primary { "(" [ arguments ] ")" | "[" expression "]" } ;
primary      = NUMBER | STRING | "ИСТИНА" | "ЛОЖЬ" | "ПУСТО" | IDENT
             | "(" expression ")" | "[" [ arguments ] "]" ;
arguments    = expression { "," expression } ;
```

Newlines separate statements. The parser uses recursive descent for statements and precedence levels equivalent to a Pratt parser for expressions.
