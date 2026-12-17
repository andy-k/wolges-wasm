// Copyright (C) 2020-2026 Andy Kurnia.

// a toy test of serde and serde_json, on toy types: it takes every feature of
// their public interface that the requests and answers use, once, in each
// direction the crate uses it, so that an upgrade that changes one of them
// fails here, apart from the tests of the crate's own code

// a field the request must give, null among the values it may take
fn nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    <Option<T> as serde::Deserialize>::deserialize(deserializer)
}

// a field given, null among the values it may take; one left out takes its
// default
fn given<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

// a play as a request names one, its variant's name in a field of its own
#[derive(serde::Deserialize)]
#[serde(tag = "action")]
enum Play {
    #[serde(rename = "exchange")]
    Exchange { tiles: Box<[u8]> },
    #[serde(rename = "play")]
    Place {
        down: bool,
        idx: i8,
        word: Box<[i8]>,
        bonus: i32,
    },
}

// read both ways
#[derive(serde::Deserialize, serde::Serialize)]
struct Weighted {
    tiles: Vec<u8>,
    weight: f64,
}

// a nested request
#[derive(serde::Deserialize)]
struct Search {
    plies: u8,
    #[serde(deserialize_with = "nullable")]
    most: Option<usize>,
}

// a number, an object, or a play, whichever reads
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Pick {
    Index(usize),
    Id { id: u32 },
    Play(Play),
}

// a request, each type a request's field takes
#[derive(serde::Deserialize)]
struct Request {
    rack: Vec<u8>,
    #[serde(rename = "board")]
    board_tiles: Vec<Vec<i8>>,
    lexicon: String,
    count: usize,
    exchanges: i16,
    scores: Vec<i32>,
    turn: u8,
    zero_turns: u16,
    pass: bool,
    ms: f64,
    #[serde(deserialize_with = "nullable")]
    seed: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    handle: Option<u32>,
    #[serde(deserialize_with = "nullable")]
    square: Option<[usize; 2]>,
    #[serde(deserialize_with = "nullable")]
    made: Option<[i16; 2]>,
    #[serde(deserialize_with = "nullable")]
    search: Option<Search>,
    #[serde(alias = "leaves")]
    kept: Vec<Weighted>,
    unseen: Vec<Vec<u8>>,
    plays: Vec<Play>,
    pick: Pick,
}

// a change to a request: a field left out stays, null among its values
#[derive(serde::Deserialize)]
struct Change {
    #[serde(default, deserialize_with = "given")]
    plies: Option<Option<usize>>,
    known: Option<Vec<u8>>,
}

// a count, a whole number where it fits, else a float
#[derive(serde::Serialize)]
#[serde(untagged)]
enum Count {
    Exact(u128),
    Float(f64),
}

// a draw and those after it
#[derive(serde::Serialize)]
struct Draw {
    tiles: Vec<u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    drawn: Vec<Draw>,
}

// fields written into another's object
#[derive(serde::Serialize)]
struct Inner {
    n: u64,
    pair: [usize; 2],
}

// an answer, each type an answer's field takes
#[derive(serde::Serialize)]
struct Answer<'a> {
    #[serde(flatten)]
    inner: &'a Inner,
    row: i8,
    handle: u32,
    tiles: &'a [u8],
    mean: f64,
    scores: [f64; 2],
    none: Option<f64>,
    state: &'static str,
    stopped: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skipped: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    depth: Option<Option<i8>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pinned: bool,
    count: Count,
    draws: Vec<Draw>,
    leaves: Vec<Weighted>,
    squares: Squares<'a>,
}

// a play's result, its variant's name in a field of its own, a variant's
// fields with another's flattened in
#[derive(serde::Serialize)]
#[serde(tag = "result")]
enum Scored<'a> {
    #[serde(rename = "error")]
    Error { error: String },
    #[serde(rename = "scored")]
    Scored {
        valid: bool,
        #[serde(flatten)]
        inner: &'a Inner,
    },
}

// rows written by hand as a list each, null where a square has no value
struct Squares<'a>(&'a [Option<i32>], usize);

impl serde::Serialize for Squares<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.chunks(self.1))
    }
}

// a list written by hand an element at a time, refused at a value below 0
struct Listed<'a>(&'a [i32]);

impl serde::Serialize for Listed<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = serializer.serialize_seq(Some(self.0.len()))?;
        for &n in self.0 {
            if n < 0 {
                return Err(serde::ser::Error::custom(format!("{n} is below 0")));
            }
            seq.serialize_element(&Scored::Error {
                error: n.to_string(),
            })?;
        }
        seq.end()
    }
}

// a writer that takes every byte, as the answers' writer does
struct Kept(Vec<u8>);

impl std::io::Write for Kept {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// every serde and serde_json feature the requests and answers use, on toy
// types: each field type read and written, null and a field left out, the
// attributes, enums tagged and untagged, Serialize written by hand, the reads
// (from_str, from_value) and writes (to_string, to_writer, to_value), Value,
// and the text of an error
#[test]
fn serde_reads_the_toy_requests_and_writes_the_toy_answers() {
    let request = serde_json::json!({
        "rack": [0, 26], "board": [[0, -1], [3, 0]], "lexicon": "x", "count": 3,
        "exchanges": -32768, "scores": [-5, 400], "turn": 255, "zero_turns": 65535,
        "pass": true, "ms": 2.5, "seed": 18446744073709551615u64, "handle": null,
        "square": [1, 14], "made": [0, 32767], "search": {"plies": 2, "most": null},
        "leaves": [{"tiles": [5], "weight": 0.25}], "unseen": [[], [1, 2]],
        "plays": [
            {"action": "exchange", "tiles": []},
            {"action": "play", "down": false, "idx": -2, "word": [0, -3], "bonus": 5,
             "score": 99}
        ],
        "pick": {"id": 7}, "ignored": [1]
    });
    let text = request.to_string();
    let read = serde_json::from_str::<Request>(&text).unwrap();
    assert_eq!(
        (read.rack, read.board_tiles),
        (vec![0, 26], vec![vec![0, -1], vec![3, 0]])
    );
    assert_eq!(
        (read.lexicon.as_str(), read.count, read.exchanges),
        ("x", 3, i16::MIN)
    );
    assert_eq!(
        (read.scores, read.turn, read.zero_turns),
        (vec![-5, 400], 255, 65535)
    );
    assert!(read.pass);
    assert_eq!(read.ms, 2.5);
    // a u64 past 2^53 reads exactly
    assert_eq!((read.seed, read.handle), (Some(u64::MAX), None));
    assert_eq!(
        (read.square, read.made),
        (Some([1, 14]), Some([0, i16::MAX]))
    );
    let search = read.search.unwrap();
    assert_eq!((search.plies, search.most), (2, None));
    assert_eq!(read.kept.len(), 1);
    assert_eq!(
        (read.kept[0].tiles.as_slice(), read.kept[0].weight),
        (&[5][..], 0.25)
    );
    assert_eq!(read.unseen, [vec![], vec![1, 2]]);
    assert!(matches!(&read.plays[0], Play::Exchange { tiles } if tiles.is_empty()));
    let Play::Place {
        down,
        idx,
        word,
        bonus,
    } = &read.plays[1]
    else {
        panic!("not a place");
    };
    assert!(!down && *idx == -2 && word[..] == [0, -3] && *bonus == 5);
    assert!(matches!(read.pick, Pick::Id { id: 7 }));
    // the other forms of an untagged enum, in its order
    let pick = |json: serde_json::Value| serde_json::from_value::<Pick>(json).unwrap();
    assert!(matches!(pick(serde_json::json!(4)), Pick::Index(4)));
    let play = pick(serde_json::json!({"action": "exchange", "tiles": [1]}));
    assert!(matches!(play, Pick::Play(Play::Exchange { .. })));
    assert!(serde_json::from_value::<Pick>(serde_json::json!("x")).is_err());
    // kept under its own name too, and a refusal of each kind, with its text
    let renamed = text.replace("\"leaves\"", "\"kept\"");
    assert_eq!(
        serde_json::from_str::<Request>(&renamed)
            .unwrap()
            .kept
            .len(),
        1
    );
    let refused = |text: String| match serde_json::from_str::<Request>(&text) {
        Ok(_) => panic!("read"),
        Err(e) => e,
    };
    let missing = refused(text.replace("\"handle\":null,", ""));
    assert!(missing.is_data());
    assert!(
        missing
            .to_string()
            .starts_with("missing field `handle` at line 1 column "),
        "{missing}"
    );
    assert!(
        format!("{missing:?}").starts_with("Error(\"missing field `handle`\", line: 1, column: "),
        "{missing:?}"
    );
    assert!(refused(text.replace("-32768", "-32769")).is_data());
    assert!(refused(text.replace("\"turn\":255", "\"turn\":256")).is_data());
    assert!(refused(text.replace("\"idx\":-2", "\"idx\":\"-2\"")).is_data());
    assert!(refused(text.replace("\"action\":\"play\"", "\"action\":\"pass\"")).is_data());
    assert!(refused(text[..text.len() - 1].to_string()).is_eof());
    assert!(refused(text.replace("[1,14]", "[1]")).is_data());

    // a change: left out, null, a value; an Option of its own left out
    let change = |json: &str| serde_json::from_str::<Change>(json).unwrap();
    assert_eq!(change("{}").plies, None);
    assert_eq!(change(r#"{"plies":null}"#).plies, Some(None));
    assert_eq!(change(r#"{"plies":3}"#).plies, Some(Some(3)));
    assert_eq!(change(r#"{"known":[1]}"#).known, Some(vec![1]));
    assert_eq!(change(r#"{"known":null}"#).known, None);

    // a field of the request read by hand from a Value
    let value = serde_json::from_str::<serde_json::Value>(&text).unwrap();
    assert!(value.get("nope").is_none());
    let rack = serde_json::from_value::<Vec<usize>>(value.get("rack").unwrap().clone()).unwrap();
    assert_eq!(rack, [0, 26]);
    let none = serde_json::from_value::<Option<usize>>(value["handle"].clone()).unwrap();
    assert_eq!(none, None);
    assert_eq!(value["ms"].as_f64(), Some(2.5));
    assert!(serde_json::from_value::<usize>(value["lexicon"].clone()).is_err());

    let inner = Inner {
        n: (1 << 53) + 1,
        pair: [0, 9],
    };
    let squares = [Some(-1), None, None, Some(2)];
    let answer = |mean: f64, count: Count| Answer {
        inner: &inner,
        row: -1,
        handle: u32::MAX,
        tiles: &[1, 2],
        mean,
        scores: [1.5, f64::NEG_INFINITY],
        none: None,
        state: "open",
        stopped: None,
        skipped: None,
        depth: Some(None),
        pinned: false,
        count,
        draws: vec![Draw {
            tiles: vec![1],
            drawn: vec![Draw {
                tiles: vec![],
                drawn: vec![],
            }],
        }],
        leaves: vec![Weighted {
            tiles: vec![],
            weight: 1.0,
        }],
        squares: Squares(&squares, 2),
    };
    let written = serde_json::to_string(&answer(0.5, Count::Exact(u128::MAX))).unwrap();
    assert_eq!(
        written,
        concat!(
            r#"{"n":9007199254740993,"pair":[0,9],"row":-1,"handle":4294967295,"#,
            r#""tiles":[1,2],"mean":0.5,"scores":[1.5,null],"none":null,"state":"open","#,
            r#""stopped":null,"depth":null,"count":340282366920938463463374607431768211455,"#,
            r#""draws":[{"tiles":[1],"drawn":[{"tiles":[]}]}],"#,
            r#""leaves":[{"tiles":[],"weight":1.0}],"squares":[[-1,null],[null,2]]}"#
        )
    );
    // NaN and the infinities written as null; a float count as a float
    let nan = serde_json::to_value(answer(f64::NAN, Count::Float(1e30))).unwrap();
    assert_eq!(nan["mean"], serde_json::Value::Null);
    assert_eq!(nan["count"].as_f64(), Some(1e30));
    let mut kept = Kept(Vec::new());
    serde_json::to_writer(&mut kept, &answer(0.5, Count::Exact(u128::MAX))).unwrap();
    assert_eq!(kept.0, written.as_bytes());
    // the others' fields
    let mut pinned = answer(0.5, Count::Exact(0));
    (pinned.pinned, pinned.skipped, pinned.depth) = (true, Some(1.0), Some(Some(-2)));
    pinned.stopped = Some("time");
    let pinned = serde_json::to_value(pinned).unwrap();
    assert_eq!(
        (pinned["pinned"].as_bool(), pinned["skipped"].as_f64()),
        (Some(true), Some(1.0))
    );
    assert_eq!(
        (pinned["depth"].as_i64(), pinned["stopped"].as_str()),
        (Some(-2), Some("time"))
    );

    let scored = [
        Scored::Error {
            error: "bad".into(),
        },
        Scored::Scored {
            valid: true,
            inner: &inner,
        },
    ];
    assert_eq!(
        serde_json::to_string(&scored).unwrap(),
        concat!(
            r#"[{"result":"error","error":"bad"},"#,
            r#"{"result":"scored","valid":true,"n":9007199254740993,"pair":[0,9]}]"#
        )
    );
    assert_eq!(
        serde_json::to_string(&Listed(&[1, 2])).unwrap(),
        r#"[{"result":"error","error":"1"},{"result":"error","error":"2"}]"#
    );
    let refused = serde_json::to_string(&Listed(&[1, -2])).err().unwrap();
    assert_eq!(refused.to_string(), "-2 is below 0");
    assert_eq!(
        serde_json::from_str::<Weighted>(
            &serde_json::to_string(&answer(0.5, Count::Float(0.0)).leaves[0]).unwrap()
        )
        .unwrap()
        .weight,
        1.0
    );
}
