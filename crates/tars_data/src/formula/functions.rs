//! Every function that a formula can use, with what it takes and gives.

/// What a function takes at one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Want {
    Any,
    Text,
    Number,
    /// Numbers, or lists of them.
    Numbers,
    Date,
    List,
    /// A text or a list.
    Long,
    Page,
    /// Worked out for each item of the list before it, as `current`.
    Each,
    /// A new name for a value.
    Name,
}

/// What a function gives back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Give {
    Text,
    Number,
    Truth,
    Date,
    Texts,
    /// The same as its first argument.
    Same,
    /// An item of its first argument.
    Item,
    /// Decided by its other arguments.
    Special,
}

/// How often the last argument can be there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Last {
    Once,
    MayMiss,
    /// None or more of them.
    Many,
}

/// Functions in a list are put together by what they work with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionGroup {
    Logic,
    Text,
    Number,
    Date,
    List,
    Page,
}

impl FunctionGroup {
    pub const ALL: [Self; 6] = [
        Self::Logic,
        Self::Text,
        Self::Number,
        Self::Date,
        Self::List,
        Self::Page,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Logic => "Logic",
            Self::Text => "Text",
            Self::Number => "Numbers",
            Self::Date => "Dates",
            Self::List => "Lists",
            Self::Page => "Pages",
        }
    }
}

macro_rules! functions {
    ($($group:ident { $($id:ident $name:literal [$($want:ident),*] $last:ident $give:ident
        $signature:literal $about:literal { $($example:literal = $result:literal),+ $(,)? })* })*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Function { $($($id,)*)* }

        impl Function {
            pub const ALL: &[Self] = &[$($(Self::$id,)*)*];

            pub const fn name(self) -> &'static str {
                match self { $($(Self::$id => $name,)*)* }
            }

            pub const fn group(self) -> FunctionGroup {
                match self { $($(Self::$id => FunctionGroup::$group,)*)* }
            }

            /// How it is written, such as "round(number, decimals)".
            pub const fn signature(self) -> &'static str {
                match self { $($(Self::$id => $signature,)*)* }
            }

            pub const fn about(self) -> &'static str {
                match self { $($(Self::$id => $about,)*)* }
            }

            /// Formulas with what they give.
            pub const fn examples(self) -> &'static [(&'static str, &'static str)] {
                match self { $($(Self::$id => &[$(($example, $result),)+],)*)* }
            }

            pub(super) const fn wants(self) -> &'static [Want] {
                match self { $($(Self::$id => &[$(Want::$want,)*],)*)* }
            }

            pub(super) const fn last(self) -> Last {
                match self { $($(Self::$id => Last::$last,)*)* }
            }

            pub(super) const fn gives(self) -> Give {
                match self { $($(Self::$id => Give::$give,)*)* }
            }
        }
    };
}

functions! {
    Logic {
        If "if" [Any, Any, Any] MayMiss Special "if(condition, then, else)"
            "The second value if the condition is true, and the third if not." {
            "if(true, 1, 2)" = "1", "if(false, 1, 2)" = "2", "if(false, 1)" = "empty" }
        Ifs "ifs" [Any, Any, Any] Many Special "ifs(condition, value, …, else)"
            "The value after the first condition that is true, or else the last one." {
            "ifs(true, 1, true, 2, 3)" = "1", "ifs(false, 1, false, 2, 3)" = "3",
            "ifs(false, 1, true, 2)" = "2", "ifs(false, 1, false, 2)" = "empty" }
        And "and" [Any, Any] Many Truth "and(a, b)" "True if every value is true." {
            "and(true, false)" = "false", "true && true" = "true", "true and false" = "false" }
        Or "or" [Any, Any] Many Truth "or(a, b)" "True if any value is true." {
            "or(true, false)" = "true", "false || false" = "false", "false or true" = "true" }
        Not "not" [Any] Once Truth "not(value)" "True if the value is false." {
            "not(true)" = "false", "!false" = "true", "not true" = "false" }
        Empty "empty" [Any] MayMiss Special "empty(value)"
            "Whether there is nothing, 0 or false. Without a value, it is nothing." {
            "empty(0)" = "true", "empty([])" = "true", "empty(\"\")" = "true",
            "empty(\"a\")" = "false", "empty()" = "empty" }
        Equal "equal" [Any, Any] Once Truth "equal(a, b)" "Whether both are the same." {
            "equal(1, 1)" = "true", "\"a\" == \"b\"" = "false" }
        Unequal "unequal" [Any, Any] Once Truth "unequal(a, b)" "Whether they differ." {
            "unequal(1, 2)" = "true", "\"a\" != \"a\"" = "false" }
        Let "let" [Name, Any, Any] Once Special "let(name, value, formula)"
            "Gives a value a name and uses it in a formula." {
            "let(person, \"Alan\", \"Hello, \" + person + \"!\")" = "\"Hello, Alan!\"",
            "let(radius, 4, round(pi() * radius ^ 2))" = "50" }
        Lets "lets" [Name, Any, Any] Many Special "lets(a, 1, b, 2, …, formula)"
            "Gives several values a name. Each can use the ones before it." {
            "lets(a, \"Hello\", b, \"world\", a + \" \" + b)" = "\"Hello world\"",
            "lets(base, 3, height, 8, base * height / 2)" = "12",
            "lets(a, 2, b, a + 1, b)" = "3" }
    }
    Text {
        Length "length" [Long] Once Number "length(text or list)" "How many letters or items there are." {
            "length(\"hello\")" = "5", "length([1, 2, 3])" = "3", "\"नोट\".length" = "3" }
        Substring "substring" [Text, Number, Number] MayMiss Text "substring(text, start, end)"
            "The letters from one place up to another. The first letter is at 0." {
            "substring(\"Notion\", 0, 3)" = "\"Not\"", "substring(\"Notion\", 3)" = "\"ion\"",
            "substring(\"ab\", 5)" = "empty" }
        Contains "contains" [Text, Text] Once Truth "contains(text, search)" "Whether a text has another in it." {
            "contains(\"Notion\", \"ot\")" = "true", "contains(\"Notion\", \"x\")" = "false" }
        Test "test" [Text, Text] Once Truth "test(text, pattern)"
            "Whether a text fits a regular expression." {
            "test(\"Notion\", \"Not\")" = "true", "test(\"Notion\", \"\\\\d\")" = "false" }
        Match "match" [Text, Text] Once Texts "match(text, pattern)"
            "Every part that fits a regular expression." {
            "match(\"Notion Notion\", \"Not\")" = "[\"Not\", \"Not\"]",
            "match(\"Notion 123 Notion 456\", \"\\\\d+\")" = "[\"123\", \"456\"]" }
        Replace "replace" [Text, Text, Text] Once Text "replace(text, pattern, new)"
            "Replaces the first part that fits a regular expression." {
            "replace(\"Notion Notion\", \"N\", \"M\")" = "\"Motion Notion\"" }
        ReplaceAll "replaceAll" [Text, Text, Text] Once Text "replaceAll(text, pattern, new)"
            "Replaces every part that fits a regular expression." {
            "replaceAll(\"Notion Notion\", \"N\", \"M\")" = "\"Motion Motion\"",
            "replaceAll(\"Notion 123\", \"\\\\d\", \"\")" = "\"Notion \"",
            "replaceAll(\"a-b\", \"(\\\\w)-(\\\\w)\", \"$2-$1\")" = "\"b-a\"" }
        Lower "lower" [Text] Once Text "lower(text)" "Without capital letters." {
            "lower(\"NOTION\")" = "\"notion\"" }
        Upper "upper" [Text] Once Text "upper(text)" "In capital letters." {
            "upper(\"notion\")" = "\"NOTION\"" }
        Repeat "repeat" [Text, Number] Once Text "repeat(text, times)" "The same text many times." {
            "repeat(\"0\", 4)" = "\"0000\"", "repeat(\"0\", -1)" = "empty" }
        Trim "trim" [Text] Once Text "trim(text)" "Without spaces around it." {
            "\" notion \".trim()" = "\"notion\"" }
        Link "link" [Text, Text] Once Text "link(text, url)" "Text that opens a web page." {
            "link(\"Notion\", \"https://notion.so\")" = "\"Notion\"" }
        Style "style" [Text, Text] Many Text "style(text, \"b\", \"red\")"
            "Adds b, i, u, s, c, a colour, or a colour with _background." {
            "style(\"Notion\", \"b\", \"u\")" = "\"Notion\"",
            "style(\"Notion\", \"blue\", \"gray_background\")" = "\"Notion\"" }
        Unstyle "unstyle" [Text, Text] Many Text "unstyle(text, \"b\")"
            "Removes some of the style, or all of it." {
            "unstyle(style(\"Text\", \"b\"))" = "\"Text\"", "unstyle(\"Text\", \"b\")" = "\"Text\"" }
        Format "format" [Any] Once Text "format(value)" "Any value as text." {
            "format(1234)" = "\"1234\"", "format(true)" = "\"true\"",
            "format(parseDate(\"2026-12-26\"))" = "\"26 December 2026\"" }
        Split "split" [Text, Text] Once Texts "split(text, separator)" "Cuts a text into a list." {
            "split(\"apple,pear,orange\", \",\")" = "[\"apple\", \"pear\", \"orange\"]" }
    }
    Number {
        Add "add" [Any, Any] Once Special "add(a, b)" "The sum, or two texts joined." {
            "add(5, 10)" = "15", "5 + 10" = "15", "\"hello\" + \"world\"" = "\"helloworld\"" }
        Subtract "subtract" [Number, Number] Once Number "subtract(a, b)" "The difference." {
            "subtract(5, 10)" = "-5", "5 - 10" = "-5" }
        Multiply "multiply" [Number, Number] Once Number "multiply(a, b)" "The product." {
            "multiply(5, 10)" = "50", "5 * 10" = "50" }
        Divide "divide" [Number, Number] Once Number "divide(a, b)" "The quotient. Empty if b is 0." {
            "divide(5, 10)" = "0.5", "5 / 10" = "0.5", "5 / 0" = "empty" }
        Mod "mod" [Number, Number] Once Number "mod(a, b)" "What is left after dividing." {
            "mod(5, 10)" = "5", "7 % 4" = "3", "-7 % 4" = "-3" }
        Pow "pow" [Number, Number] Once Number "pow(base, exponent)" "The base to the power of the exponent." {
            "pow(5, 10)" = "9765625", "5 ^ 10" = "9765625", "2 ^ 3 ^ 2" = "512", "-2 ^ 2" = "-4" }
        Min "min" [Numbers] Many Number "min(numbers)" "The smallest number." {
            "min(4, 1, 2)" = "1", "min([1, 2, 3])" = "1" }
        Max "max" [Numbers] Many Number "max(numbers)" "The largest number." {
            "max(1, 2, 3)" = "3", "max([1, 2, 3])" = "3" }
        Sum "sum" [Numbers] Many Number "sum(numbers)" "All numbers together." {
            "sum(1, 2, 3)" = "6", "sum([1, 2, 3], 4, 5)" = "15", "sum([])" = "0" }
        Median "median" [Numbers] Many Number "median(numbers)" "The number in the middle." {
            "median(1, 2, 4)" = "2", "median([1, 2, 3], 4)" = "2.5" }
        Mean "mean" [Numbers] Many Number "mean(numbers)" "The average." {
            "mean(1, 2, 3)" = "2", "mean([1, 2, 3], 4, 5)" = "3" }
        Abs "abs" [Number] Once Number "abs(number)" "Without its sign." { "abs(-10)" = "10" }
        Round "round" [Number, Number] MayMiss Number "round(number, decimals)"
            "Rounded to whole numbers, or to some decimals." {
            "round(0.4)" = "0", "round(-0.6)" = "-1", "round(1.234, 0)" = "1",
            "round(1.234, 2)" = "1.23", "round(1234, -2)" = "1200" }
        Ceil "ceil" [Number] Once Number "ceil(number)" "Rounded up." {
            "ceil(0.4)" = "1", "ceil(-0.6)" = "0" }
        Floor "floor" [Number] Once Number "floor(number)" "Rounded down." {
            "floor(0.4)" = "0", "floor(-0.6)" = "-1" }
        Sqrt "sqrt" [Number] Once Number "sqrt(number)" "The square root." {
            "sqrt(4)" = "2", "sqrt(7)" = "2.6457513111", "sqrt(-1)" = "empty" }
        Cbrt "cbrt" [Number] Once Number "cbrt(number)" "The cube root." {
            "cbrt(64)" = "4", "cbrt(9)" = "2.0800838231" }
        Exp "exp" [Number] Once Number "exp(number)" "e to the power of the number." {
            "exp(1)" = "2.7182818285" }
        Ln "ln" [Number] Once Number "ln(number)" "The natural logarithm." {
            "ln(10)" = "2.302585093" }
        Log10 "log10" [Number] Once Number "log10(number)" "The logarithm to base 10." {
            "log10(100000)" = "5" }
        Log2 "log2" [Number] Once Number "log2(number)" "The logarithm to base 2." {
            "log2(1024)" = "10" }
        Sign "sign" [Number] Once Number "sign(number)" "1, -1 or 0." {
            "sign(-10)" = "-1", "sign(10)" = "1", "sign(0)" = "0" }
        Pi "pi" [] Once Number "pi()" "The number π." { "pi()" = "3.1415926536" }
        E "e" [] Once Number "e()" "The base of the natural logarithm." { "e()" = "2.7182818285" }
        ToNumber "toNumber" [Any] Once Number "toNumber(value)" "The number in a text, date or checkbox." {
            "toNumber(\"2\")" = "2", "toNumber(true)" = "1", "toNumber(\"a\")" = "empty",
            "toNumber(fromTimestamp(1689024900000))" = "1689024900000" }
        FormatNumber "formatNumber" [Number, Text, Number] MayMiss Text "formatNumber(number, \"usd\", decimals)"
            "A number as text: commas, percent, or a currency such as usd or inr." {
            "formatNumber(1234.5, \"usd\", 0)" = "\"$1,235\"",
            "formatNumber(1234.5, \"commas\")" = "\"1,234.5\"",
            "formatNumber(0.25, \"percent\")" = "\"25%\"" }
    }
    Date {
        Now "now" [] Once Date "now()" "This day and time." { "now()" = "26 December 2026 10:30" }
        Today "today" [] Once Date "today()" "This day, without a time." { "today()" = "26 December 2026" }
        Timestamp "timestamp" [Date] Once Number "timestamp(date)" "Milliseconds since 1970." {
            "timestamp(parseDate(\"1970-01-02\"))" = "86400000" }
        FromTimestamp "fromTimestamp" [Number] Once Date "fromTimestamp(number)" "The date of a timestamp." {
            "fromTimestamp(1689024900000)" = "10 July 2023 21:35" }
        ParseDate "parseDate" [Text] Once Date "parseDate(text)" "The date in a text such as 2026-12-26." {
            "parseDate(\"2022-01-01\")" = "1 January 2022",
            "parseDate(\"2022-01-01T00:00Z\")" = "1 January 2022 00:00",
            "parseDate(\"soon\")" = "empty" }
        FormatDate "formatDate" [Date, Text] Once Text "formatDate(date, \"D MMMM YYYY\")"
            "A date as text, with your own pattern." {
            "formatDate(now(), \"MMMM D, Y\")" = "\"December 26, 2026\"",
            "formatDate(now(), \"MM/DD/YYYY\")" = "\"12/26/2026\"",
            "formatDate(now(), \"h:mm A\")" = "\"10:30 AM\"",
            "formatDate(now(), \"dddd [week] W\")" = "\"Saturday week 52\"" }
        Minute "minute" [Date] Once Number "minute(date)" "From 0 to 59." {
            "minute(parseDate(\"2023-07-10T17:35Z\"))" = "35" }
        Hour "hour" [Date] Once Number "hour(date)" "From 0 to 23." {
            "hour(parseDate(\"2023-07-10T17:35Z\"))" = "17" }
        Day "day" [Date] Once Number "day(date)" "The day of the week: Monday is 1 and Sunday is 7." {
            "day(parseDate(\"2023-07-10T17:35Z\"))" = "1" }
        DayOfMonth "date" [Date] Once Number "date(date)" "The day of the month." {
            "date(parseDate(\"2023-07-10T17:35Z\"))" = "10" }
        Week "week" [Date] Once Number "week(date)" "The week of the year." {
            "week(parseDate(\"2023-01-02\"))" = "1" }
        Month "month" [Date] Once Number "month(date)" "January is 1." {
            "month(parseDate(\"2023-07-10T17:35Z\"))" = "7" }
        Year "year" [Date] Once Number "year(date)" "The year." { "year(now())" = "2026" }
        DateAdd "dateAdd" [Date, Number, Text] Once Date "dateAdd(date, 1, \"days\")"
            "A later date. Use years, quarters, months, weeks, days, hours or minutes." {
            "dateAdd(today(), 1, \"days\")" = "27 December 2026",
            "dateAdd(parseDate(\"2026-01-31\"), 1, \"months\")" = "28 February 2026",
            "dateAdd(now(), 30, \"minutes\")" = "26 December 2026 11:00",
            "dateAdd(today(), 1, \"quarters\")" = "26 March 2027" }
        DateSubtract "dateSubtract" [Date, Number, Text] Once Date "dateSubtract(date, 1, \"days\")"
            "An earlier date, with the same units." {
            "dateSubtract(today(), 2, \"months\")" = "26 October 2026",
            "dateSubtract(today(), 3, \"years\")" = "26 December 2023" }
        DateBetween "dateBetween" [Date, Date, Text] Once Number "dateBetween(a, b, \"days\")"
            "How long after b the date a is, in whole units." {
            "dateBetween(parseDate(\"2026-12-26\"), parseDate(\"2026-12-20\"), \"days\")" = "6",
            "dateBetween(parseDate(\"2022-09-07\"), parseDate(\"2023-09-07\"), \"days\")" = "-365",
            "dateBetween(parseDate(\"2030-01-01\"), now(), \"years\")" = "3" }
        DateRange "dateRange" [Date, Date] Once Date "dateRange(start, end)" "A date with an end." {
            "dateRange(parseDate(\"2022-09-07\"), parseDate(\"2023-09-07\"))" = "7 September 2022 → 7 September 2023" }
        DateStart "dateStart" [Date] Once Date "dateStart(range)" "The start of a range." {
            "dateStart(dateRange(parseDate(\"2022-09-07\"), parseDate(\"2023-09-07\")))" = "7 September 2022" }
        DateEnd "dateEnd" [Date] Once Date "dateEnd(range)" "The end of a range." {
            "dateEnd(dateRange(parseDate(\"2022-09-07\"), parseDate(\"2023-09-07\")))" = "7 September 2023",
            "dateEnd(today())" = "26 December 2026" }
    }
    List {
        At "at" [List, Number] Once Item "at(list, place)" "The item at a place. The first is at 0." {
            "at([1, 2, 3], 1)" = "2", "at([1, 2, 3], 9)" = "empty" }
        First "first" [List] Once Item "first(list)" "The first item." {
            "first([1, 2, 3])" = "1", "first([])" = "empty" }
        Last "last" [List] Once Item "last(list)" "The last item." { "last([1, 2, 3])" = "3" }
        Slice "slice" [List, Number, Number] MayMiss Same "slice(list, start, end)"
            "The items from one place up to another." {
            "slice([1, 2, 3], 1, 2)" = "[2]", "slice([\"a\", \"b\", \"c\"], 1)" = "[\"b\", \"c\"]" }
        Concat "concat" [List, List] Many Special "concat(list, list)" "Several lists as one." {
            "concat([1, 2], [3, 4])" = "[1, 2, 3, 4]" }
        Sort "sort" [List, Each] MayMiss Same "sort(list, by)"
            "The items in order, or in the order of something about them." {
            "sort([3, 1, 2])" = "[1, 2, 3]", "sort([3, 1, 2], -current)" = "[3, 2, 1]" }
        Reverse "reverse" [List] Once Same "reverse(list)" "The items the other way round." {
            "reverse([\"green\", \"eggs\", \"ham\"])" = "[\"ham\", \"eggs\", \"green\"]" }
        Join "join" [List, Text] Once Text "join(list, separator)" "The items as one text." {
            "join([\"a\", \"b\", \"c\"], \", \")" = "\"a, b, c\"", "join([\"dog\", \"go\"], \"\")" = "\"doggo\"" }
        Unique "unique" [List] Once Same "unique(list)" "Every item only once." {
            "unique([1, 1, 2])" = "[1, 2]" }
        Includes "includes" [List, Any] Once Truth "includes(list, value)" "Whether a value is in the list." {
            "includes([\"a\", \"b\", \"c\"], \"b\")" = "true", "includes([1, 2, 3], 4)" = "false" }
        Find "find" [List, Each] Once Item "find(list, condition)" "The first item that fits." {
            "find([\"a\", \"b\", \"c\"], current == \"b\")" = "\"b\"",
            "find([1, 2, 3], current > 100)" = "empty" }
        FindIndex "findIndex" [List, Each] Once Number "findIndex(list, condition)"
            "The place of the first item that fits, or -1." {
            "findIndex([\"a\", \"b\", \"c\"], current == \"b\")" = "1",
            "findIndex([1, 2, 3], current > 100)" = "-1" }
        Filter "filter" [List, Each] Once Same "filter(list, condition)" "Only the items that fit." {
            "filter([1, 2, 3], current > 1)" = "[2, 3]",
            "filter([\"a\", \"b\", \"c\"], current == \"a\")" = "[\"a\"]" }
        Some "some" [List, Each] Once Truth "some(list, condition)" "Whether any item fits." {
            "some([1, 2, 3], current == 2)" = "true",
            "some([\"a\", \"b\", \"c\"], current.length > 2)" = "false" }
        Every "every" [List, Each] Once Truth "every(list, condition)" "Whether all items fit." {
            "every([1, 2, 3], current > 0)" = "true",
            "every([\"a\", \"b\", \"c\"], current == \"b\")" = "false" }
        Map "map" [List, Each] Once Special "map(list, formula)" "Something about each item." {
            "map([1, 2, 3], current + 1)" = "[2, 3, 4]",
            "map([1, 2, 3], current + index)" = "[1, 3, 5]" }
        Flat "flat" [List] Once Special "flat(list)" "Takes items out of the lists in a list." {
            "flat([[1, 2], [3, 4]])" = "[1, 2, 3, 4]" }
    }
    Page {
        Id "id" [Page] MayMiss Text "id(page)" "The ID of a page, or of this one." {
            "length(id())" = "36" }
    }
}

impl Function {
    pub(super) fn named(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|function| function.name() == name)
    }
}
