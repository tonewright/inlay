// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Standalone timing probe built against each library revision by tools/edits.py.

#[path="../benches/fixtures/mod.rs"]
#[allow(dead_code)]
mod fixtures;
#[path="../benches/fixtures/parts.rs"]
mod parts;

use inlay::Parsed;
use std::{fs::File, hint::black_box, io::Write, time::Instant};

struct Probe(Option<File>);

impl Probe {
    fn bytes(&mut self, data:&[u8]) {
        if let Some(file)=&mut self.0 {
            file.write_all(&(data.len() as u64).to_le_bytes()).unwrap();
            file.write_all(data).unwrap();
        }
    }

    fn measure<T>(&self, name:&str, mut work:impl FnMut()->T) {
        if self.0.is_some() { return; }
        black_box(work());
        let mut batch=[0.;7];
        for t in &mut batch {
            let start=Instant::now();
            let mut n=0;
            while start.elapsed().as_millis()<8 {
                black_box(work());
                n+=1;
            }
            *t=start.elapsed().as_secs_f64()*1e6 / n as f64;
        }
        batch.sort_by(f64::total_cmp);
        println!("{name}\t{}",batch[3]);
    }

    fn parse(&mut self, label:&str, data:&[u8]) {
        self.bytes(data);
        let json=&data[inlay::json_chunk(data).unwrap()];
        let decode=||serde_json::from_slice::<serde_json::Value>(black_box(json)).unwrap();
        let parse=||Parsed::of(black_box(data)).unwrap();
        assert_eq!(&decode(),parse().document());
        self.measure(&format!("{label} JSON"),decode);
        self.measure(&format!("{label} parse"),parse);
    }
}

fn main() {
    let mut probe=Probe(std::env::args_os().nth(1).map(|p|File::create(p).unwrap()));
    for stride in [12,32] {
        let data=fixtures::sample(60_000,stride/4);
        let label=format!("{stride} B stride");
        probe.parse(&label,&data);
        let p=Parsed::of(&data).unwrap();
        let mut rows=p.positions(0).unwrap();
        for row in &mut rows { row[1]=0.5; }
        let write=||Parsed::of(&data).unwrap().positions_to_bytes(0,&rows).unwrap();
        let out=write();
        let changed=Parsed::validated(&out).unwrap();
        assert_eq!(changed.positions(0).unwrap(),rows);
        let compare=||p.check_position_changes(&changed,0).unwrap();
        compare();
        probe.bytes(&out);
        probe.measure(&format!("{label} parse + edit + output"),write);
        probe.measure(&format!("{label} compare"),compare);
    }
    for count in [1,400,4000] {
        let flat=parts::model(count,false);
        let split=parts::model(count,true);
        let mut input=Vec::new();
        flat.write_to(&mut input).unwrap();
        let mut segmented=Vec::new();
        split.write_to(&mut segmented).unwrap();
        assert_eq!(input,segmented);
        let label=format!("primitives={count}");
        probe.parse(&label,&input);
        let source=Parsed::validated(&input).unwrap();
        let mut rows=source.positions(0).unwrap();
        for (case,vertex) in [("first",0),("last",rows.len()-1)] {
            let original=rows[vertex];
            rows[vertex][0]=0.5;
            let edit=||Parsed::of(&input).unwrap().positions_to_bytes(0,&rows).unwrap();
            let one=edit();
            assert_eq!(Parsed::validated(&one).unwrap().positions(0).unwrap(),rows);
            probe.bytes(&one);
            probe.measure(&format!("{label} parse + edit {case} + output"),edit);
            rows[vertex]=original;
        }

        parts::move_all(&mut rows);
        let expected=source.with_positions(0,&rows).unwrap().to_bytes().unwrap();
        assert_eq!(Parsed::validated(&expected).unwrap().positions(0).unwrap(),rows);
        probe.bytes(&expected);
        let fragmented=(count>1).then_some((&split,count));
        for (file,pieces) in [(&flat,1)].into_iter().chain(fragmented) {
            let p=file.parsed();
            assert_eq!(p.bin().runs().filter(|b| !b.is_empty()).count(),pieces);
            let name=format!("{label} runs={pieces}");
            let write=||file.parsed().positions_to_bytes(0,&rows).unwrap();
            assert_eq!(write(),expected);
            probe.measure(&format!("{name} preflight"),||p.check_position_edit(0).unwrap());
            probe.measure(&format!("{name} borrow + edit all + output"),write);
        }
    }
}
