# Puštanje NađiStan API-ja u rad

Produkcijski Compose je zaseban projekat za jedan Linux server s Docker Compose v2. Koristi vlastiti PostgreSQL volumen. Postojeći razvojni podaci se ne prenose automatski. Planiraj prozor održavanja za nadogradnju i testiraj povrat iz backupa prije svake migracije. Migracija 004 poništava sesije nepotvrđenih lokalnih računa.

## Konfiguracija

DNS za API_DOMAIN treba voditi na server. Otvori TCP 80 i 443 prema Caddyju. API i PostgreSQL nemaju javne portove. Caddy zamjenjuje X-Real-IP adresom direktnog klijenta. Ako postoji dodatni proxy ili CDN, prvo konfiguriraj povjerenje samo za njegove adrese i provjeri stvarnu IP adresu na stagingu.

U korijenu izvan Gita kreiraj .env.production s dozvolama 0600 ili postavi vrijednosti iz upravitelja tajni. Pristup Docker daemonu ograniči na operatere. Varijable okruženja su vidljive korisnicima s Docker ovlastima.

| Varijabla | Vrijednost |
|---|---|
| DB_PASSWORD, API_DB_PASSWORD, BACKUP_DB_PASSWORD | Tri različite nasumične heksadecimalne lozinke od 32 bajta, svaku generiši sa openssl rand -hex 32. |
| API_DOMAIN | DNS ime API-ja bez sheme i putanje. |
| FRONTEND_ORIGIN | Puna HTTPS adresa frontenda bez završne kose crte. |
| SMTP_HOST, SMTP_USER, SMTP_PASSWORD | SMTP servis sa obaveznim STARTTLS na portu 587. |
| MAIL_FROM | Potvrđena adresa pošiljaoca. Provjeri SPF, DKIM i DMARC kod provajdera. |
| RESTIC_REPOSITORY | Zasebno prethodno inicijalizovano Restic odredište, npr. s3:https://s3.eu-central-1.amazonaws.com/privatni-bucket/nadjistan. Vrijednost /repository je samo lokalni volumen. |
| RESTIC_PASSWORD | Zasebna duga tajna za dešifriranje, čuvati i izvan servera. |
| BACKUP_ACCESS_KEY, BACKUP_SECRET_KEY, BACKUP_REGION | Pristup samo odredištu backupa kod korištenja S3. |
| PHOTO_BACKEND | local za privatni Docker volumen ili s3 za privatni bucket. |
| PHOTO_BUCKET, PHOTO_REGION, PHOTO_ENDPOINT | Za s3 odaberi zaseban bucket, regiju i opcionalni HTTPS endpoint. Omogući pristup preko putanje bucketa. |
| PHOTO_ACCESS_KEY, PHOTO_SECRET_KEY | API treba čitanje, upis i brisanje objekata samo u tom bucketu. |
| BACKUP_PHOTO_ACCESS_KEY, BACKUP_PHOTO_SECRET_KEY | Posebna S3 uloga za čitanje fotografija u backup procesu. |
| GOOGLE_CLIENT_ID | OAuth web client s odobrenim originom. Prazna vrijednost isključuje Google prijavu. |

Na Linuxu iz korijena repozitorija koristi sljedeće komande.

```sh
dc() { docker compose --env-file .env.production -f compose.production.yaml "$@"; }
dc config -q
dc build api backup
# Samo za potpuno novo udaljeno odredište jednom pokreni
# dc run --rm --no-deps backup restic init
dc up -d --wait
dc ps -a
dc logs --tail 40 migrate grants api proxy
```

Servisi migrate i grants trebaju završiti s kodom 0. Aplikacija koristi ograničenu ulogu nadji_api. Pri svakoj novoj tabeli provjeri dozvole u deploy/grants.sql. Za prvi administratorski račun operater kroz `dc exec db psql -U nadjistan -d nadjistan` provjerava identitet i adresu računa te postavlja is_admin samo za potvrđeni ID. Zabilježi ko je odobrio dodjelu. API nema rutu za dodjelu te uloge.

## Fotografije i nadogradnja

Prije prve migracije 005 napravi i provjeri puni pg_dump stare baze. Zaustavi stare API instance. Nakon migracije API prenosi stare slike iz bytea, provjerava čitanjem i ažurira red transakcijski. ID ostaje isti. Postupak se nastavlja nakon prekida. Za velike biblioteke produži prozor održavanja. Provjeri da je broj redova gdje je data IS NOT NULL nula. API odbija start ako prvi postojeći objekt nije čitljiv. Pri promjeni skladišta zaustavi upise, prenesi sve datoteke bez promjene ključeva i provjeri manifest prije promjene PHOTO_BACKEND. Ne mijenjaj tip skladišta samostalno na popunjenoj bazi.

Zahtjev za brisanje uklanja pristup odmah. Pozadinski posao fizički uklanja prethodno obrisane i nedovršene objekte nakon 24 sata. Zatvaranje oglasa čuva slike. Backup može sadržati ranije obrisane podatke do isteka retencije.

## Automatski backup i povrat

Servis backup pravi prvu kopiju na pokretanju i sljedeću 24 sata nakon uspjeha. Nakon greške ponavlja za 10 minuta. Uloga nadji_backup ima pristup čitanju. Isti PostgreSQL snimak služi za pg_dump i manifest fotografija. Svaku fotografiju provjerava SHA-256 prije Restic upisa. Čuva 14 dnevnih, 8 sedmičnih i 6 mjesečnih tačaka i izvršava prune. Rezerviši slobodan prostor za punu nešifriranu radnu kopiju tokom izvođenja na šifriranom disku. Ograniči pristup hostu i odredištu. Lokalni volumen dijeli rizik kvara hosta. Zaštiti odvojeno odredište nezavisnom kopijom ili verzionisanjem koje aplikacijski ključevi ne mogu obrisati.

```sh
dc logs --tail 40 backup
dc exec backup restic snapshots --tag market
dc exec backup restic check --read-data
```

Za probni povrat na izolovanom serveru koristi praznu putanju i novu bazu. Primjer koristi varijablu SNAPSHOT s odabranim ID-em i prethodno definisanu funkciju dc. Za restic restore koristi istu konfiguraciju odredišta i lozinku. Ne usmjeravaj probni povrat na radni servis.

```sh
set -eu
umask 077
mkdir recovery
dc run --rm --no-deps -v "$PWD/recovery:/restore" backup restic restore "$SNAPSHOT" --verify --target /restore
(cd recovery/work && if test -s manifest; then awk '{print $1 "  photos/" $2}' manifest > verify.txt && sha256sum -c verify.txt; fi)
dc exec -T db createdb -U nadjistan restore_test
dc exec -T db pg_restore --exit-on-error --no-owner -U nadjistan -d restore_test < recovery/work/database.dump
dc exec -T db psql -U nadjistan -d restore_test -c 'SELECT version,success FROM _sqlx_migrations'
```

Pri oporavku zaustavi upise. Obnovi bazu i sve fajlove iz recovery/work/photos u prazno skladište pod originalnim ključevima. Lokalni volumen mora biti dostupan UID-u 10001. Provjeri broj redova, slike i migracije. Poništi sessions i challenges u obnovljenoj bazi, ponovo primijeni grants i testiraj API prije preusmjeravanja prometa. Ukloni privremene podatke prema politici čuvanja. Vježbu ponavljaj redovno.

## Monitoring

Prometheus sluša samo na 127.0.0.1:9090 na serveru. Koristi SSH tunel za pristup. API izlaže /metrics samo na internom portu 9091. Pravila u deploy/rules.yml pokrivaju nedostupnost API-ja i baze, neuspjeh ili izostanak backupa preko 26 sati, greške fotografija ili pošte, stopu odgovora 5xx i p95 latenciju. HTTP trajanje se mjeri do početka odgovora. Provjeri /targets i /alerts. Prometheus prikazuje upozorenja lokalno. Prije produkcije postavi vanjski Alertmanager s kontaktima dežurne ekipe i nezavisnu provjeru dostupnosti hosta.

## Uslovi prije otvaranja za javnost

- Provjeri javni TLS, /health, CORS, WSS, stvarni dolazak potvrde i promjene lozinke, frontend stranice /verify i /reset, Google prijavu i odbijanje neispravnih tokena.
- Provjeri konkurentne zahtjeve na ciljnom hardveru. Po instanci postoje 3 mjesta za tešku obradu i 500 WebSocket veza. To su ograničenja, bez garancije kapaciteta. Kontroliši memoriju, CPU, broj veza, latencije, greške 429/5xx, veličinu baze i starost backupa. Uključi vanjski nadzor i upozorenja.
- Slanje e-maila koristi tri pokušaja iz memorije procesa. Restart može prekinuti isporuku. Nadzirati SMTP greške i koristiti ponovno slanje. Za garantovanu obradu uvesti trajni red. Odredi kvote i trošak skladištenja prije rasta prometa.
- Odredi rokove čuvanja, proces brisanja podataka, administratore i postupak za žalbe. Napravi sigurnosnu reviziju i provjeru zavisnosti prije izlaganja javnom internetu. Ograniči pristup računima administratora i zaštiti ih dodatnim faktorom preko kontrolisanog pristupnog sloja.
