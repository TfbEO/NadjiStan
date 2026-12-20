# Sigurnosni pregled NađiStan API-ja

Pregled obuhvata kod aplikacije, zaključane Rust zavisnosti, izolaciju Docker servisa, DB privilegije i integracijske provjere na sintetičkim podacima. Rezultati vrijede za testirani kod i lokalne uslove. Nije izvršena nezavisna revizija infrastrukture, javnog TLS-a, vanjskog SMTP-a ili stvarnih cloud naloga.

## Nalazi i primijenjene mjere

| Područje | Promjena i provjera |
|---|---|
| Rust zavisnosti | Prva provjera prijavila je četiri nalaza. Nadogradnja object_store na 0.14.3 donosi quick-xml 0.42.0. Korištenje sqlx-core i sqlx-postgres uklanja opcionalne SQLite i MySQL zavisnosti iz Cargo.lock. Ponovljeni cargo audit 0.23.0 je pregledao 333 zavisnosti bez prijavljenih ranjivosti. |
| Otvoreno upozorenje | RUSTSEC-2026-0543 označava chrono 0.4.46 kao neodržavan. Koriste ga i aplikacija i object_store. Pratiti objave i mogućnost zamjene u oba dijela. |
| Mediji | API prije učitavanja tijela provjerava sesiju, vlasništvo i kvotu. Do 24 pokušaja po korisniku u minuti. Dvostruka provjera ograničenja od 12 fotografija pod zaključavanjem. Klijentska imena fajlova se ne koriste. Privatni ključevi se generišu na serveru. Javna ruta čita samo fotografije aktivnih oglasa. |
| Ponašanje kod grešaka | Nakon upisa provjerava se sadržaj ponovnim čitanjem. Nedovršeni upisi ulaze u red za čišćenje. Poseban test obuhvata migraciju stare fotografije, kopiranje, obnovu i odbijanje pogrešne kontrolne sume. |
| Tajne i ovlasti | Produkcijski backup čita bazu kao nadji_backup. Provjereno je da ta uloga ne može ažurirati accounts i da nadji_api ne može mijenjati is_admin. Dodijeliti odvojene S3 ključeve za čitanje pri backupu. |
| Monitoring | Javna ruta /metrics vraća 404. Interni port 9091 nije objavljen na hostu. Metrike koriste HTTP status bez sadržaja poruka, URL parametara, tokena ili identiteta. |
| Autorizacija | Testovi pokrivaju verifikaciju, ponovnu upotrebu linkova, reset i opoziv sesija, izolaciju razgovora i privatnih kolekcija, moderaciju, ograničavanje zahtjeva i tuđe fotografije. |

## Ponovljiva provjera

Pokreni testove iz README-a u zasebnom projektu nadjistancheck. Test namjerno mijenja jednu kontrolnu sumu u testnoj bazi i zatim je vraća. Za provjeru kompatibilnosti sa S3 na čistom testnom projektu prvo izgradi `docker compose -p nadjistancheck build backup`, pa pri pokretanju i gašenju dodaj `-f compose.yaml -f tests/s3.yaml` prije up i down. Ovaj profil koristi privremeni rclone S3 servis s testnim podacima bez javnog porta. Ne koristiti u produkciji.

Za provjeru Rust zavisnosti izvrši `cargo install cargo-audit --locked` i `cargo audit`. Provjeri upozorenja i pregledaj promjene u Cargo.lock pri svakoj nadogradnji.

## Prije javnog otvaranja

- Provjeri zabranu javnog pristupa bucketu, domenu i certifikate, pravila zadržavanja i stvarni povrat s udaljenog odredišta. Nadzirati i pristup ključevima te prostor na disku za privremene podatke.
- Ograniči pristup Docker hostu i internim mrežama. Isključi razvojne servise na produkciji. Uvedi MFA za administratore i nadzor njihove aktivnosti.
- Poveži Alertmanager i provjeri isporuku probne obavijesti. Uspostavi nezavisnu provjeru dostupnosti hosta. Provjeri sistemske pakete i slike kontejnera u procesu izgradnje i zamrzni provjerene digest vrijednosti pri objavi.
- Prijave sigurnosnih problema dostavljati privatno održavaocima repozitorija. Izostaviti lozinke, tokene, lične podatke i stvarne sadržaje poruka.
