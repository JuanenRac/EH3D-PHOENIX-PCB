// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ulp/tests/xml_functions.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The functions that read an XML text, run by whole programs written for this test.

use eh3d_phoenix_ulp::codes::{RUN_ARGUMENTS, RUN_TYPE};
use eh3d_phoenix_ulp::{analyse, run_source, Support, UlpSettings, Verdict, World};

fn run(source: &str) -> Result<String, &'static str> {
    run_source(
        source,
        &UlpSettings::default(),
        &Support::shipped(),
        World::default(),
    )
    .map(|o| o.output)
    .map_err(|d| d.code)
}

const JOB: &str = r#"string job = "<job name=\"demo\" units=\"mm\"><out n=\"1\">top.gbr</out><out n=\"2\">bot.gbr</out></job>";
"#;

#[test]
fn a_program_reads_texts_attributes_and_elements() {
    let source = format!(
        r#"{JOB}
printf("%s %s|", xmlattribute(job, "job", "name"), xmlattribute(job, "job/out", "n"));
printf("%s|%s|", xmltext(job, "job/out"), xmltext(job, "job/none"));
string names[], tags[], parts[];
int n = xmlattributes(names, job, "job");
printf("%d %s %s|", n, names[0], names[1]);
n = xmltags(tags, job, "job");
printf("%d %s|", n, tags[1]);
n = xmlelements(parts, job, "job/out");
printf("%d %s", n, xmltext(parts[1], "out"));
"#
    );
    assert_eq!(
        run(&source).unwrap(),
        "demo 1|top.gbr||2 name units|2 out|2 bot.gbr"
    );
}

#[test]
fn wrong_arguments_and_a_text_that_is_not_xml_are_errors_and_the_report_allows_them() {
    assert_eq!(run(r#"xmltext("<a>", "a");"#), Err(RUN_ARGUMENTS));
    assert_eq!(run(r#"xmltext("<a/>");"#), Err(RUN_ARGUMENTS));
    assert!(run(r#"xmltags(1, "<a/>", "a");"#).is_err());
    assert_eq!(run(r#"xmltext(1, "a");"#), Err(RUN_TYPE));
    assert_eq!(run(r#"printf("[%s]", xmltext("", "a"));"#).unwrap(), "[]");
    let report = analyse(
        "test.ulp",
        r#"string a[]; int n = xmlelements(a, "<a/>", "a");"#,
        &UlpSettings::default(),
        &Support::shipped(),
    );
    assert_eq!(report.verdict, Verdict::Covered);
    assert!(report.runnable, "{:?}", report.not_run());
}
