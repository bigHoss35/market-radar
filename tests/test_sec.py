import unittest
from market_radar.sec import Edgar, parse_annual, parse_filings
from market_radar.core import RadarError


class SecTest(unittest.TestCase):
    def test_filings_and_links(self):
        result = parse_filings(123, {"filings":{"recent":{
            "form":["8-K","OTHER"], "filingDate":["2026-12-15","2026-12-12"],
            "accessionNumber":["0000000123-26-000001","0000000123-26-000002"],
            "primaryDocument":["report.htm","other.htm"], "items":["1.01",""]}}})
        self.assertEqual(len(result),1)
        self.assertEqual(result[0]["items"],"1.01")
        self.assertTrue(result[0]["url"].endswith("/report.htm"))

    def test_annual_latest_not_quarterly(self):
        def fact(start,end,filed,val,form="10-K"):
            return {"start":start,"end":end,"filed":filed,"val":val,"form":form,"accn":"0000000123-26-000001"}
        data={"facts":{"us-gaap":{"Revenues":{"units":{"USD":[
            fact("2025-01-01","2025-12-31","2026-02-10",100),
            fact("2025-01-01","2025-12-31","2026-03-01",105,"10-K/A"),
            fact("2026-01-01","2026-03-31","2026-05-01",35,"10-Q")
        ]}}}}}
        rows=parse_annual(123,data)
        self.assertEqual(rows[0]["value"],105)
        self.assertEqual(rows[0]["end"],"2025-12-31")

    def test_contact_validation(self):
        with self.assertRaises(RadarError):
            Edgar().lookup("ABC","not-email")

if __name__=="__main__":
    unittest.main()
